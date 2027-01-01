//! The rtex processes a preview has stopped, until each one has gone.

use futures::FutureExt as _;
use futures::future::{self, BoxFuture, Shared};

pub(super) struct Stops(Shared<BoxFuture<'static, ()>>);

impl Stops {
    pub(super) fn new() -> Self {
        Self(future::ready(()).boxed().shared())
    }

    /// `stop` is a task already running: it is over once rtex has gone.
    pub(super) fn add(&mut self, stop: impl Future<Output = ()> + Send + 'static) {
        self.0 = future::join(stop, self.done()).map(drop).boxed().shared();
    }

    /// Ready once every stop added so far has finished.
    pub(super) fn done(&self) -> Shared<BoxFuture<'static, ()>> {
        self.0.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::channel::oneshot;

    /// Every order in which up to four stops can finish.
    #[test]
    fn done_waits_for_every_stop_whatever_order_they_finish_in() {
        for count in 1..=4 {
            let orders: usize = (1..=count).product();
            for order in 0..orders {
                let mut stops = Stops::new();
                let mut running: Vec<_> = (0..count)
                    .map(|_| {
                        let (finish, finished) = oneshot::channel::<()>();
                        stops.add(finished.map(drop));
                        finish
                    })
                    .collect();
                let mut done = stops.done();
                let mut left = order;
                while !running.is_empty() {
                    assert!(
                        (&mut done).now_or_never().is_none(),
                        "{count} stops, order {order}"
                    );
                    let next = left % running.len();
                    left /= running.len();
                    // A receiver is gone only if `add` forgot its stop.
                    running.remove(next).send(()).ok();
                }
                assert!(
                    done.now_or_never().is_some(),
                    "{count} stops, order {order}"
                );
            }
        }
    }
}
