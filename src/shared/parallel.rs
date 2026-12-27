// SPDX-License-Identifier: EUPL-1.2
//! Work done on several threads.

use std::num::NonZeroUsize;

/// The stack of each thread, in bytes, which deep queries need: as much as Linux and macOS give
/// a program's first thread, and eight times what Windows does.
pub const STACK: usize = 8 << 20;

/// What `make` makes of each of `items`, in their order: on the calling thread for one
/// item; else on at most as many threads as the machine runs at once, each a run of
/// consecutive items in the caller's span, with [`STACK`]. A run whose thread cannot start is made on the calling thread; the
/// first panic, in the items' order, ends the caller once the threads before it end.
pub fn in_parallel<T: Sync, U: Send>(items: &[T], make: impl Fn(&T) -> U + Sync) -> Vec<U> {
    if items.len() < 2 {
        return items.iter().map(make).collect();
    }
    let size = items.len().div_ceil(std::thread::available_parallelism().map_or(1, NonZeroUsize::get));
    let span = tracing::Span::current();
    std::thread::scope(|threads| {
        let runs: Vec<_> = (items.chunks(size))
            .map(|run| {
                let builder = std::thread::Builder::new().stack_size(STACK);
                (run, builder.spawn_scoped(threads, || span.in_scope(|| run.iter().map(&make).collect::<Vec<_>>())))
            })
            .collect();
        let mut made = Vec::with_capacity(items.len());
        for (run, started) in runs {
            match started {
                Ok(thread) => made.extend(thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))),
                Err(_) => made.extend(run.iter().map(&make)),
            }
        }
        made
    })
}
