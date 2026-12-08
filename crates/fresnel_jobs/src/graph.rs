//! Task graphs: tasks with dependencies, built once and run as many times as needed.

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

/// Identifies a task within the [`TaskGraph`] that returned it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TaskId(usize);

/// A set of tasks and the dependencies between them, run by [`JobSystem::run`].
///
/// Each task runs once per run, after every task it depends on has finished; tasks with no dependency between
/// them run in parallel. A task may only depend on tasks added before it, so a graph never has cycles.
///
/// A graph is built once and run as often as needed (typically every frame): running it allocates nothing.
/// Tasks are `FnMut`, so they can keep state between runs, and may borrow anything that outlives the graph.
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
    nodes: Vec<Node<'a>>,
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
        let id = TaskId(self.nodes.len());
        if let Some(&dependency) = dependencies.iter().find(|dependency| dependency.0 >= id.0) {
            return Err(Error::UnknownDependency { dependency });
        }
        for dependency in dependencies {
            self.nodes[dependency.0].successors.push(id.0);
        }
        self.nodes
            .push(Node::new(Box::new(task), dependencies.len()));
        Ok(id)
    }
}

impl fmt::Debug for TaskGraph<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TaskGraph")
            .field("task_count", &self.nodes.len())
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
        if graph.nodes.is_empty() {
            return;
        }
        self.registry().in_worker(|worker| run_on(worker, graph));
    }
}

/// [`JobSystem::run`] on `worker`.
fn run_on(worker: &WorkerThread, graph: &mut TaskGraph<'_>) {
    let run = GraphRun {
        nodes: graph.nodes.as_ptr(),
        pending: CountLatch::new(graph.nodes.len(), Latch::for_worker(worker.index())),
        panic: PanicSlot::new(),
    };
    let run_pointer = (&raw const run).cast_mut();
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
struct GraphRun<'a> {
    /// The graph's nodes, which do not move during the run.
    nodes: *const Node<'a>,
    /// Tasks not finished yet.
    pending: CountLatch,
    panic: PanicSlot,
}

/// A task of the graph, and the job that runs it.
#[repr(C)]
struct Node<'a> {
    /// First field, so that the header's address is the node's (see `job.rs`).
    header: JobHeader,
    /// Only called by the worker running the node, once per run.
    task: UnsafeCell<Box<dyn FnMut() + Send + 'a>>,
    /// Indices of the tasks that depend on this one.
    successors: Vec<usize>,
    predecessor_count: usize,
    /// Predecessors not finished yet in the current run; whoever brings it to zero queues the node.
    remaining_predecessors: AtomicUsize,
    /// The current run, set before the node is queued.
    run: AtomicPtr<GraphRun<'a>>,
}

impl<'a> Node<'a> {
    fn new(task: Box<dyn FnMut() + Send + 'a>, predecessor_count: usize) -> Self {
        Self {
            header: JobHeader::new(Self::execute),
            task: UnsafeCell::new(task),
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

    /// Runs the task at `header` (unless a task already panicked), then queues the successors it unblocks.
    ///
    /// # Safety
    ///
    /// `header` must come from [`Node::job_ref`], during a run, and the node must not have run yet in it.
    unsafe fn execute(header: NonNull<JobHeader>, worker: &WorkerThread) {
        // SAFETY: the node is alive and in place for the whole run (contract of `job_ref`).
        let node = unsafe { header.cast::<Self>().as_ref() };
        // SAFETY: the run outlives its nodes' execution: it waits for all of them.
        let run = unsafe { &*node.run.load(Ordering::Relaxed) };
        if !run.panic.is_set() {
            // SAFETY: only the worker running the node calls its task, once per run.
            let task = unsafe { &mut *node.task.get() };
            if let Err(payload) = panic::catch_unwind(AssertUnwindSafe(task)) {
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
