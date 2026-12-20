/// The colour every pixel of `bgra` has, if they all share one: half the
/// tiles of a page of text are blank paper.
pub(super) fn solid_colour(bgra: &[u8]) -> Option<[u8; 4]> {
    let first: [u8; 4] = bgra.get(..4)?.try_into().ok()?;
    bgra.as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| *pixel == first)
        .then_some(first)
}
