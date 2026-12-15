//! A bounded queue per generator preserves the serial order of forms and
//! candidates. Workers never borrow the index or the verifier.
use super::{Pass, Sink, Task};
use crate::index::{Directory, Route};
use crate::{
    scalar::Real,
    stack::{Operand, Raw},
    ExprIndex, Matching, Stack, Stop,
};
use std::ffi::c_long;
use std::sync::mpsc::{sync_channel, SyncSender};

#[derive(Default)]
struct Batch {
    values: Vec<(Raw, f64, Route)>,
    expressions: Vec<u8>,
    // The last batch of each form carries its prune count, even for empty forms.
    end: Option<f64>,
}

pub(super) struct Worker<'a> {
    directory: &'a Directory,
    skip: usize,
    stride: usize,
    send: &'a SyncSender<Option<Batch>>,
    batch: Batch,
}

impl Worker<'_> {
    pub(super) fn assigned(&mut self) -> bool {
        if self.skip > 0 {
            self.skip -= 1;
            return false;
        }
        self.skip = self.stride - 1;
        true
    }

    pub(super) fn flush(&mut self, end: Option<f64>) -> Result<(), Stop> {
        self.batch.end = end;
        // An early stop drops every receiver before joining the workers.
        self.send
            .send(Some(std::mem::take(&mut self.batch)))
            .map_err(|_| Stop::WorkerUnavailable)
    }

    #[inline(always)]
    pub(super) fn push(
        &mut self,
        value: Operand,
        expr: &[u8],
        hint: impl FnOnce() -> f32,
    ) -> Result<(), Stop> {
        self.batch
            .values
            .push((value.value, value.dx, self.directory.route(hint)));
        self.batch.expressions.extend_from_slice(expr);
        if self.batch.values.len() == 1024 || self.batch.expressions.len() >= 32768 {
            self.flush(None)?;
        }
        Ok(())
    }
}

impl Task<'_> {
    pub(super) fn parallel<N: Real>(
        &self,
        workers: usize,
        index: &mut ExprIndex,
        matching: &mut Matching,
    ) -> Result<Pass, Stop> {
        let cache =
            self.machine.mantissa_bits() != 53 && matching.reports.memory_limit == usize::MAX;
        let directory = &index.directory(workers);
        std::thread::scope(|scope| {
            let mut queues = Vec::with_capacity(workers);
            for skip in 0..workers {
                let (send, recv) = sync_channel(4);
                queues.push(recv);
                std::thread::Builder::new()
                    .spawn_scoped(scope, move || {
                        let mut stack = Stack::new(self.alphabet.limit as usize, None);
                        if cache {
                            stack.cache_powers();
                        }
                        let mut worker = Worker {
                            directory,
                            skip,
                            stride: workers,
                            send: &send,
                            batch: Batch::default(),
                        };
                        // Only an explicit end marker completes a pass. A disconnected
                        // queue cannot turn a failed walk into a successful partial pass.
                        if self
                            .walk::<N>(&mut stack, None, Sink::Worker(&mut worker))
                            .is_ok()
                        {
                            let _ = send.send(None);
                        }
                    })
                    .map_err(|_| Stop::WorkerUnavailable)?;
            }
            let mut pass = Pass::default();
            // Each worker visits every nth form. Drain exactly one complete
            // form per turn, regardless of completion order or batch size.
            for queue in queues.iter().cycle() {
                loop {
                    let Some(batch) = queue.recv().map_err(|_| Stop::WorkerUnavailable)? else {
                        return Ok(pass);
                    };
                    pass.generated += batch.values.len() as f64;
                    let expressions = batch.expressions.split_inclusive(|&b| b == 0);
                    for ((value, dx, route), expr) in batch.values.into_iter().zip(expressions) {
                        let top = Operand { value, dx, tag: 0 };
                        pass.inserted +=
                            c_long::from(matching.insert::<N>(index, route, &top, expr)?);
                    }
                    if let Some(pruned) = batch.end {
                        pass.pruned += pruned;
                        pass.forms += 1.;
                        break;
                    }
                }
            }
            unreachable!()
        })
    }
}
