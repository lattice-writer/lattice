//! The rtex processes a preview has stopped, until each one has gone.

use futures::FutureExt as _;
use futures::future::Shared;
use gpui::{BackgroundExecutor, Task};

pub(super) struct Stops(Shared<Task<()>>);

impl Stops {
    pub(super) fn new() -> Self {
        Self(Task::ready(()).shared())
    }

    /// Run `stop` in the background now.
    pub(super) fn add(
        &mut self,
        stop: impl Future<Output = ()> + Send + 'static,
        executor: &BackgroundExecutor,
    ) {
        let stop = executor.spawn(stop);
        let earlier = self.done();
        self.0 = executor
            .spawn(async move {
                stop.await;
                earlier.await;
            })
            .shared();
    }

    /// Ready once every stop added so far has finished.
    pub(super) fn done(&self) -> Shared<Task<()>> {
        self.0.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::channel::oneshot;
    use gpui::TestAppContext;

    /// Every order in which up to four stops can finish.
    #[gpui::test]
    fn done_waits_for_every_stop_whatever_order_they_finish_in(cx: &mut TestAppContext) {
        let executor = cx.executor();
        for count in 1..=4 {
            let orders: usize = (1..=count).product();
            for order in 0..orders {
                let mut stops = Stops::new();
                let mut running: Vec<_> = (0..count)
                    .map(|_| {
                        let (finish, finished) = oneshot::channel::<()>();
                        stops.add(finished.map(drop), &executor);
                        finish
                    })
                    .collect();
                let mut done = stops.done();
                let mut left = order;
                while !running.is_empty() {
                    executor.run_until_parked();
                    assert!(
                        (&mut done).now_or_never().is_none(),
                        "{count} stops, order {order}"
                    );
                    let next = left % running.len();
                    left /= running.len();
                    running.remove(next).send(()).unwrap();
                }
                executor.run_until_parked();
                assert!(
                    done.now_or_never().is_some(),
                    "{count} stops, order {order}"
                );
            }
        }
    }
}
