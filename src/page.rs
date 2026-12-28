/// A part of a listing. Listings are ordered by creation time.
///
/// ```
/// use stec_tenet::Page;
///
/// let third = Page::new(20, 40);
/// assert_eq!((20, 40), (third.limit, third.offset));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde_derive::Serialize, serde_derive::Deserialize)]
pub struct Page {
    /// The most items to return.
    pub limit: u32,
    /// How many items to skip.
    pub offset: u64,
}

impl Page {
    /// Skips `offset` items and returns at most `limit`.
    pub fn new(limit: u32, offset: u64) -> Self {
        Page { limit, offset }
    }

    /// `LIMIT` and `OFFSET` for the query; everything if there is no page.
    pub(crate) fn bounds(page: Option<Page>) -> (i64, i64) {
        match page {
            Some(page) => (
                i64::from(page.limit),
                i64::try_from(page.offset).unwrap_or(i64::MAX),
            ),
            None => (i64::MAX, 0),
        }
    }
}
