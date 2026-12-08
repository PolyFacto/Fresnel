//! Dependency graphs: values visited in dependency order, built once and run as many times as needed. Task
//! graphs are dependency graphs of closures.

use std::cell::UnsafeCell;
use std::fmt;
use std::panic::{self, AssertUnwindSafe};
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

use crate::error::Error;
use crate::job::{JobHeader, JobRef};
use crate::job_system::JobSystem;
use crate::latch::{CountLatch, Latch};
use crate::panic_slot::PanicSlot;
use crate::worker::WorkerThread;

/// Identifies a node within the [`DependencyGraph`] (or the task within the [`TaskGraph`]) that returned it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TaskId(usize);

/// Values and the dependencies between them, visited by [`JobSystem::run_graph`].
///
/// A run calls a function once on each value, after it has returned for every value this one depends on;
/// values with no dependency between them are visited in parallel. Each call gets the value mutably, so a value
/// can be a piece of state that one call works on (a system and its buffers), while the function borrows what
/// every call shares for that run only (the world the systems run on). A value may only depend on values added
/// before it, so a graph never has cycles.
///
/// A graph is built once and run as often as needed (typically every frame): running it allocates nothing.
///
/// ```
/// let jobs = fresnel_jobs::JobSystem::new()?;
/// let mut graph = fresnel_jobs::DependencyGraph::new();
/// let first = graph.add(0_u32, &[])?;
/// graph.add(10_u32, &[first])?;
/// let step = 2;
/// jobs.run_graph(&mut graph, |value| *value += step);
/// assert_eq!(graph.iter().copied().collect::<Vec<_>>(), [2, 12]);
/// # Ok::<(), fresnel_jobs::Error>(())
/// ```
pub struct DependencyGraph<T> {
    nodes: Vec<Node<T>>,
}

impl<T> Default for DependencyGraph<T> {
    fn default() -> Self {
        Self { nodes: Vec::new() }
    }
}

impl<T> DependencyGraph<T> {
    /// An empty graph.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `value`, to be visited after every value in `dependencies`, and returns its id.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownDependency`] if a dependency was not returned by this graph (the graph is unchanged).
    pub fn add(&mut self, value: T, dependencies: &[TaskId]) -> Result<TaskId, Error> {
        let id = TaskId(self.nodes.len());
        if let Some(&dependency) = dependencies.iter().find(|dependency| dependency.0 >= id.0) {
            return Err(Error::UnknownDependency { dependency });
        }
        for dependency in dependencies {
            self.nodes[dependency.0].successors.push(id.0);
        }
        self.nodes.push(Node::new(value, dependencies.len()));
        Ok(id)
    }

    /// The values, in the order they were added.
    pub fn iter(&self) -> impl Iterator<Item = &T> {
        // SAFETY: `&self` excludes a run, the only place values are reached through a shared node.
        self.nodes.iter().map(|node| unsafe { &*node.value.get() })
    }

    /// The values, in the order they were added.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.nodes.iter_mut().map(|node| node.value.get_mut())
    }

    /// The values, in the order they were added, taken out of the graph.
    pub fn into_values(self) -> impl Iterator<Item = T> {
        self.nodes.into_iter().map(|node| node.value.into_inner())
    }
}

impl<T> fmt::Debug for DependencyGraph<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DependencyGraph")
            .field("node_count", &self.nodes.len())
            .finish_non_exhaustive()
    }
}

/// A task of a [`TaskGraph`].
type Task<'a> = Box<dyn FnMut() + Send + 'a>;

/// A set of tasks and the dependencies between them, run by [`JobSystem::run`].
///
/// Each task runs once per run, after every task it depends on has finished; tasks with no dependency between
/// them run in parallel. A task may only depend on tasks added before it, so a graph never has cycles.
///
/// A graph is built once and run as often as needed (typically every frame): running it allocates nothing.
/// Tasks are `FnMut`, so they can keep state between runs, and may borrow anything that outlives the graph.
/// A task that needs data only borrowed for one run belongs in a [`DependencyGraph`] instead.
///
/// ```
/// use std::sync::atomic::{AtomicU32, Ordering};
///
/// let jobs = fresnel_jobs::JobSystem::new()?;
/// let (physics_steps, frames_rendered) = (AtomicU32::new(0), AtomicU32::new(0));
/// let mut frame = fresnel_jobs::TaskGraph::new();
/// let physics = frame.add(|| { physics_steps.fetch_add(1, Ordering::Relaxed); }, &[])?;
/// frame.add(|| { frames_rendered.fetch_add(1, Ordering::Relaxed); }, &[physics])?;
/// for _ in 0..3 {
///     jobs.run(&mut frame);
/// }
/// assert_eq!(frames_rendered.load(Ordering::Relaxed), 3);
/// # Ok::<(), fresnel_jobs::Error>(())
/// ```
#[derive(Default)]
pub struct TaskGraph<'a> {
    tasks: DependencyGraph<Task<'a>>,
}

impl<'a> TaskGraph<'a> {
    /// An empty graph.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `task`, to run after every task in `dependencies` has finished, and returns its id.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownDependency`] if a dependency was not returned by this graph (the graph is unchanged).
    pub fn add(
        &mut self,
        task: impl FnMut() + Send + 'a,
        dependencies: &[TaskId],
    ) -> Result<TaskId, Error> {
        self.tasks.add(Box::new(task), dependencies)
    }
}

impl fmt::Debug for TaskGraph<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TaskGraph")
            .field("task_count", &self.tasks.nodes.len())
            .finish_non_exhaustive()
    }
}

impl JobSystem {
    /// Runs every task of `graph` once, in dependency order, and returns once all have finished.
    ///
    /// # Panics
    ///
    /// Once every task has finished or been skipped: resumes the first panic of a task. Tasks that had not
    /// started when a task panicked are skipped. The graph stays usable for later runs.
    pub fn run(&self, graph: &mut TaskGraph<'_>) {
        self.run_graph(&mut graph.tasks, |task| task());
    }

    /// Calls `visit` once on every value of `graph`, in dependency order, and returns once all calls have
    /// returned.
    ///
    /// # Panics
    ///
    /// Once every call has returned or been skipped: resumes the first panic of a call. Values not visited yet
    /// when a call panicked are skipped. The graph stays usable for later runs.
    pub fn run_graph<T: Send>(
        &self,
        graph: &mut DependencyGraph<T>,
        visit: impl Fn(&mut T) + Sync,
    ) {
        if graph.nodes.is_empty() {
            return;
        }
        self.registry()
            .in_worker(|worker| run_on(worker, graph, &visit));
    }
}

/// [`JobSystem::run_graph`] on `worker`.
fn run_on<T>(
    worker: &WorkerThread,
    graph: &mut DependencyGraph<T>,
    visit: &(dyn Fn(&mut T) + Sync),
) {
    let run = GraphRun {
        nodes: graph.nodes.as_ptr(),
        pending: CountLatch::new(graph.nodes.len(), Latch::for_worker(worker.index())),
        panic: PanicSlot::new(),
        visit,
    };
    let run_pointer = (&raw const run).cast_mut().cast::<()>();
    // Through shared references only, so that `run.nodes` stays valid. Pushing a node publishes these writes
    // to the worker that takes it, and from there to every node it unblocks.
    for node in &graph.nodes {
        node.remaining_predecessors
            .store(node.predecessor_count, Ordering::Relaxed);
        node.run.store(run_pointer, Ordering::Relaxed);
    }
    for node in graph
        .nodes
        .iter()
        .filter(|node| node.predecessor_count == 0)
    {
        worker.push(node.job_ref());
    }
    worker.wait_until(run.pending.latch());
    run.panic.resume_if_set();
}

/// State of one run of a graph, on the stack of the worker waiting for it.
struct GraphRun<'r, T> {
    /// The graph's nodes, which do not move during the run.
    nodes: *const Node<T>,
    /// Nodes not visited yet.
    pending: CountLatch,
    panic: PanicSlot,
    /// What to do with each value.
    visit: &'r (dyn Fn(&mut T) + Sync),
}

/// A value of the graph, and the job that visits it.
#[repr(C)]
struct Node<T> {
    /// First field, so that the header's address is the node's (see `job.rs`).
    header: JobHeader,
    /// Only reached by the worker visiting the node, once per run, or through the graph outside runs.
    value: UnsafeCell<T>,
    /// Indices of the nodes that depend on this one.
    successors: Vec<usize>,
    predecessor_count: usize,
    /// Predecessors not visited yet in the current run; whoever brings it to zero queues the node.
    remaining_predecessors: AtomicUsize,
    /// The current run (a `GraphRun<'_, T>`), set before the node is queued.
    run: AtomicPtr<()>,
}

impl<T> Node<T> {
    fn new(value: T, predecessor_count: usize) -> Self {
        Self {
            header: JobHeader::new(Self::execute),
            value: UnsafeCell::new(value),
            successors: Vec::new(),
            predecessor_count,
            remaining_predecessors: AtomicUsize::new(0),
            run: AtomicPtr::new(ptr::null_mut()),
        }
    }

    fn job_ref(&self) -> JobRef {
        // SAFETY: the node starts with its header (`repr(C)`) and the pointer covers all of it. During a run,
        // nodes neither move nor drop (the graph is borrowed), and each is queued once: by `run_on` if it has no
        // predecessor, else by its last predecessor to finish.
        unsafe { JobRef::new(NonNull::from(self).cast()) }
    }

    /// Visits the value at `header` (unless a visit already panicked), then queues the successors it unblocks.
    ///
    /// # Safety
    ///
    /// `header` must come from [`Node::job_ref`], during a run, and the node must not have been visited yet in
    /// it.
    unsafe fn execute(header: NonNull<JobHeader>, worker: &WorkerThread) {
        // SAFETY: the node is alive and in place for the whole run (contract of `job_ref`).
        let node = unsafe { header.cast::<Self>().as_ref() };
        // SAFETY: `run_on` stored a `GraphRun<'_, T>` there, which outlives its nodes' execution: it waits for
        // all of them.
        let run = unsafe { &*node.run.load(Ordering::Relaxed).cast::<GraphRun<'_, T>>() };
        if !run.panic.is_set() {
            // SAFETY: only the worker visiting the node reaches its value, once per run; `run_graph` requires
            // `T: Send`, so the value may be used on this thread.
            let value = unsafe { &mut *node.value.get() };
            if let Err(payload) = panic::catch_unwind(AssertUnwindSafe(|| (run.visit)(value))) {
                run.panic.store(payload);
            }
        }
        for &successor_index in &node.successors {
            // SAFETY: successor indices are indices of the graph's nodes, alive for the run.
            let successor = unsafe { &*run.nodes.add(successor_index) };
            // `AcqRel`: the last predecessor acquires the others' writes, and queues the successor after them.
            if successor
                .remaining_predecessors
                .fetch_sub(1, Ordering::AcqRel)
                == 1
            {
                worker.push(successor.job_ref());
            }
        }
        // SAFETY: this node's count keeps the run alive until this call, after which it is not used.
        unsafe { CountLatch::decrement(&raw const run.pending, worker.sleep()) };
    }
}
