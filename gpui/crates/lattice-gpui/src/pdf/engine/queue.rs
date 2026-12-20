//! The draws waiting for the worker, as darkline's page renderer holds them
//! (`crates/core/src/tiles.rs`, MIT OR Apache-2.0; see
//! THIRD_PARTY_NOTICES.md): a priority queue the caller replaces whenever
//! its view moves, so work for a place the view has left is dropped.

use std::sync::{Arc, atomic::Ordering};

use anyhow::Result;
use futures::channel::oneshot;

use super::{DocId, RenderRequest, RenderedPage};

/// Where a draw waits. Every draw on a lane goes before any on the next:
/// the viewers on screen before the welcome page's first pages, the
/// citation cards' previews and the live preview's fallback pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lane {
    Screen,
    Background,
}

type Reply = oneshot::Sender<Result<RenderedPage>>;

/// One draw waiting, or under way.
pub(super) struct Job {
    /// The viewer that asked, whose next list replaces this draw; `None` for
    /// a draw nothing replaces.
    owner: Option<DocId>,
    lane: Lane,
    /// Its place in the list it came in: 0 is the first to draw.
    rank: usize,
    /// When it was asked, to take the older of two draws of one rank first.
    seq: u64,
    request: RenderRequest,
    reply: Reply,
}

impl Job {
    pub(super) fn new(
        owner: Option<DocId>,
        lane: Lane,
        rank: usize,
        request: RenderRequest,
        reply: Reply,
    ) -> Self {
        Self {
            owner,
            lane,
            rank,
            seq: 0,
            request,
            reply,
        }
    }

    pub(super) fn into_parts(self) -> (RenderRequest, Reply) {
        (self.request, self.reply)
    }
}

/// The part of a request that makes it the same drawing as another.
fn same_drawing(a: &RenderRequest, b: &RenderRequest) -> bool {
    (a.doc, a.generation, a.page, a.width_px, a.region, a.dark)
        == (b.doc, b.generation, b.page, b.width_px, b.region, b.dark)
}

#[derive(Default)]
pub(super) struct Renders {
    waiting: Vec<Job>,
    /// The draw the worker is on: its owner, so a new list does not queue
    /// it twice.
    in_flight: Option<(Option<DocId>, RenderRequest)>,
    next_seq: u64,
}

impl Renders {
    pub(super) fn push(&mut self, mut job: Job) {
        job.seq = self.next_seq;
        self.next_seq += 1;
        self.waiting.push(job);
    }

    /// `requests` (best first) in place of every draw `owner` has waiting.
    /// The receiver of each is returned in order, `None` for one the worker
    /// is already drawing.
    pub(super) fn replace(
        &mut self,
        owner: DocId,
        lane: Lane,
        requests: Vec<RenderRequest>,
    ) -> Vec<Option<oneshot::Receiver<Result<RenderedPage>>>> {
        self.waiting.retain(|job| job.owner != Some(owner));
        requests
            .into_iter()
            .enumerate()
            .map(|(rank, request)| {
                if let Some((in_flight_owner, drawing)) = &self.in_flight
                    && *in_flight_owner == Some(owner)
                    && !drawing.cancel.load(Ordering::Relaxed)
                    && same_drawing(drawing, &request)
                {
                    return None;
                }
                let (reply, receiver) = oneshot::channel();
                self.push(Job::new(Some(owner), lane, rank, request, reply));
                Some(receiver)
            })
            .collect()
    }

    /// The draw to do next: the best rank of the first lane that has one,
    /// the oldest asked first among equals. Draws their askers gave up on
    /// (`cancel` set) or no longer await are dropped on the way.
    pub(super) fn take(&mut self) -> Option<Job> {
        self.waiting
            .retain(|job| !job.request.cancel.load(Ordering::Relaxed) && !job.reply.is_canceled());
        let best = self
            .waiting
            .iter()
            .enumerate()
            .min_by_key(|(_, job)| (job.lane, job.rank, job.seq))
            .map(|(at, _)| at)?;
        let job = self.waiting.remove(best);
        self.in_flight = Some((job.owner, clone_request(&job.request)));
        Some(job)
    }

    /// The worker is done with what `take` gave it.
    pub(super) fn finished(&mut self) {
        self.in_flight = None;
    }

    #[cfg(test)]
    pub(super) fn waiting(&self) -> usize {
        self.waiting.len()
    }
}

fn clone_request(request: &RenderRequest) -> RenderRequest {
    RenderRequest {
        doc: request.doc,
        generation: request.generation,
        page: request.page,
        width_px: request.width_px,
        region: request.region,
        dark: request.dark,
        cancel: Arc::clone(&request.cancel),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::engine::PixelRect;

    fn request(doc: u64, page: usize) -> RenderRequest {
        RenderRequest {
            doc: DocId(doc),
            generation: 1,
            page,
            width_px: 640,
            region: Some(PixelRect {
                x: 0,
                y: 0,
                w: 512,
                h: 512,
            }),
            dark: false,
            cancel: Default::default(),
        }
    }

    fn pages(renders: &mut Renders) -> Vec<usize> {
        let mut taken = Vec::new();
        while let Some(job) = renders.take() {
            taken.push(job.request.page);
            renders.finished();
        }
        taken
    }

    // A viewer's draws go in the order it listed them, whatever the order
    // they were asked in.
    #[test]
    fn a_list_draws_best_first() {
        let mut renders = Renders::default();
        let receivers = renders.replace(
            DocId(1),
            Lane::Screen,
            vec![request(1, 7), request(1, 3), request(1, 5)],
        );
        assert!(receivers.iter().all(Option::is_some));
        assert_eq!(pages(&mut renders), vec![7, 3, 5]);
    }

    // The viewer moved: its next list replaces what it had waiting, and the
    // old asks end unanswered.
    #[test]
    fn a_new_list_replaces_the_viewers_old_one() {
        let mut renders = Renders::default();
        let mut old = renders.replace(DocId(1), Lane::Screen, vec![request(1, 1), request(1, 2)]);
        let _new = renders.replace(DocId(1), Lane::Screen, vec![request(1, 9)]);
        assert_eq!(renders.waiting(), 1);
        let mut first = old.remove(0).unwrap();
        assert!(first.try_recv().is_err());
        assert_eq!(pages(&mut renders), vec![9]);
    }

    // Another viewer's list is left alone by this viewer's. Both remaining
    // draws are rank 0, so the older ask (viewer 2's) goes first: the order
    // follows when each was asked, not which viewer or document it is.
    #[test]
    fn a_list_leaves_other_viewers_draws() {
        let mut renders = Renders::default();
        let _a = renders.replace(DocId(1), Lane::Screen, vec![request(1, 1)]);
        let _b = renders.replace(DocId(2), Lane::Screen, vec![request(2, 2)]);
        let _c = renders.replace(DocId(1), Lane::Screen, vec![request(1, 3)]);
        assert_eq!(renders.waiting(), 2);
        assert_eq!(pages(&mut renders), vec![2, 3]);
    }

    // The screen's draws go before the background's, however late they
    // came.
    #[test]
    fn the_screen_goes_before_the_background() {
        let mut renders = Renders::default();
        let (reply, _keep) = oneshot::channel();
        renders.push(Job::new(None, Lane::Background, 0, request(9, 100), reply));
        let _screen = renders.replace(DocId(1), Lane::Screen, vec![request(1, 4), request(1, 5)]);
        assert_eq!(pages(&mut renders), vec![4, 5, 100]);
    }

    // A draw cancelled while under way is asked for again with a fresh flag:
    // the old answer will never come, so the new ask must be queued.
    #[test]
    fn a_cancelled_draw_under_way_is_queued_again() {
        let mut renders = Renders::default();
        let first = request(1, 1);
        let old_flag = first.cancel.clone();
        let _first = renders.replace(DocId(1), Lane::Screen, vec![first]);
        renders.take().unwrap();
        old_flag.store(true, Ordering::Relaxed);
        let again = renders.replace(DocId(1), Lane::Screen, vec![request(1, 1)]);
        assert!(again[0].is_some());
        renders.finished();
        assert_eq!(pages(&mut renders), vec![1]);
    }

    // A draw its asker cancelled is not drawn.
    #[test]
    fn a_cancelled_draw_is_dropped() {
        let mut renders = Renders::default();
        let gone = request(1, 1);
        gone.cancel.store(true, Ordering::Relaxed);
        let _asked = renders.replace(DocId(1), Lane::Screen, vec![gone, request(1, 2)]);
        assert_eq!(pages(&mut renders), vec![2]);
    }

    // A list that repeats the draw under way does not queue it again: its
    // answer reaches the asker it was first given to.
    #[test]
    fn the_draw_under_way_is_not_queued_twice() {
        let mut renders = Renders::default();
        let _first = renders.replace(DocId(1), Lane::Screen, vec![request(1, 1), request(1, 2)]);
        let under_way = renders.take().unwrap();
        assert_eq!(under_way.request.page, 1);
        let next = renders.replace(DocId(1), Lane::Screen, vec![request(1, 2), request(1, 1)]);
        assert!(next[0].is_some());
        assert!(next[1].is_none());
        renders.finished();
        assert_eq!(pages(&mut renders), vec![2]);
    }
}
