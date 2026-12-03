use vstd::prelude::*;

verus! {

/// A retry counter, mirroring `RetryCounter` in `cache/task.rs`.
///
/// Production's `reset` is omitted: no production path calls it.
pub struct RetryCounter {
    pub retry_count: usize,
}

impl RetryCounter {
    /// Creates a counter with every retry available.
    pub fn new(max_num_retries_allowed: usize) -> (result: Self)
        ensures
            result.retry_count == max_num_retries_allowed,
    {
        Self { retry_count: max_num_retries_allowed }
    }

    /// Consumes one retry if any is left.
    ///
    /// # Returns
    ///
    /// The number of retries left before the call, which is 0 when none was left.
    pub fn retry(&mut self) -> (result: usize)
        ensures
            old(self).retry_count == 0 ==> result == 0 && final(self).retry_count == 0,
            old(self).retry_count > 0 ==> result == old(
                self,
            ).retry_count && final(self).retry_count == old(self).retry_count - 1,
    {
        if self.retry_count == 0 {
            return 0;
        }
        let num_retries_left = self.retry_count;
        self.retry_count = self.retry_count - 1;
        num_retries_left
    }
}

}
