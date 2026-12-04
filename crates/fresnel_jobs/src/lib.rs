//! Job system of the Fresnel engine: runs work in parallel on a pool of worker threads,
//! with lock-free, work-stealing queues.
