// Ported from ProteoWizard pwiz/utility/misc/IntegerSet.cpp at ed8dc8a (Apache-2.0). See NOTICE.

//! `int_set`: a set of integers stored as a union of closed intervals.
//! pwiz: `pwiz::util::IntegerSet`.

use crate::error::{FilterError, Result};
use crate::istream::IStream;
use std::fmt;

/// A closed interval of integers. pwiz: `IntegerSet::Interval`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    /// pwiz `begin`.
    pub begin: i32,
    /// pwiz `end`.
    pub end: i32,
}

impl Interval {
    /// pwiz `Interval(a)`.
    pub fn single(a: i32) -> Self {
        Interval { begin: a, end: a }
    }

    /// pwiz `Interval(a, b)`: errors if `a > b`.
    pub fn new(a: i32, b: i32) -> Result<Self> {
        if a > b {
            return Err(FilterError::runtime(
                "[IntegerSet::Interval] Instantiation with a>b",
            ));
        }
        Ok(Interval { begin: a, end: b })
    }

    /// pwiz `contains(n)`.
    pub fn contains(&self, n: i32) -> bool {
        n >= self.begin && n <= self.end
    }

    /// pwiz `operator>>(istream&, Interval&)` for one whitespace-free token.
    /// Like pwiz, a token that matches neither form but passes the character
    /// check leaves `interval` partly or wholly unchanged (pwiz reuses the
    /// `istream_iterator` value).
    fn parse_token(buffer: &str, interval: &mut Interval) -> Result<()> {
        // first try format [a,b]
        let (mut open, mut comma, mut close) = (0u8, 0u8, 0u8);
        let (mut a, mut b) = (0i32, 0i32);
        IStream::new(buffer)
            .read_char(&mut open)
            .read_i32(&mut a)
            .read_char(&mut comma)
            .read_i32(&mut b)
            .read_char(&mut close);
        if open == b'[' && comma == b',' && close == b']' {
            interval.begin = a;
            interval.end = b;
            return Ok(());
        }

        // now try format a[-][b]
        if !buffer.bytes().all(|c| c.is_ascii_digit() || c == b'-') {
            return Err(FilterError::runtime(format!(
                "invalid syntax \"{buffer}\" for IntegerSet interval; should be [Start,End], Start-End, Start- or just Start, where Start and End are integers"
            )));
        }
        let mut dash = 0u8;
        let (mut a, mut b) = (0i32, 0i32);
        let mut iss2 = IStream::new(buffer);
        iss2.read_i32(&mut a);
        if iss2.ok() {
            interval.begin = a;
            interval.end = a;
        }
        iss2.read_char(&mut dash);
        if dash == b'-' {
            interval.end = i32::MAX;
        }
        iss2.read_i32(&mut b);
        if iss2.ok() {
            interval.end = b;
        }
        Ok(())
    }
}

impl fmt::Display for Interval {
    /// pwiz `operator<<(ostream&, const Interval&)`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.end == i32::MAX {
            write!(f, "{}-", self.begin)
        } else if self.begin == i32::MIN {
            write!(f, "-{}", self.end)
        } else {
            write!(f, "[{},{}]", self.begin, self.end)
        }
    }
}

/// A virtual container of integers stored as sorted, merged intervals.
/// pwiz: `IntegerSet`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IntegerSet {
    intervals: Vec<Interval>,
}

impl IntegerSet {
    /// pwiz `IntegerSet()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// pwiz `IntegerSet(a)`.
    pub fn single(a: i32) -> Self {
        let mut s = Self::new();
        s.insert(a);
        s
    }

    /// pwiz `IntegerSet(a, b)`.
    pub fn range(a: i32, b: i32) -> Result<Self> {
        let mut s = Self::new();
        s.insert_range(a, b)?;
        Ok(s)
    }

    /// pwiz `IntegerSet::positive` (`1-`).
    pub fn positive() -> Self {
        IntegerSet {
            intervals: vec![Interval {
                begin: 1,
                end: i32::MAX,
            }],
        }
    }

    /// Parses `text` as an int_set (pwiz `IntegerSet` plus `parse(text)`).
    pub fn parsed(text: &str) -> Result<Self> {
        let mut s = Self::new();
        s.parse(text)?;
        Ok(s)
    }

    /// The intervals, sorted and merged.
    pub fn intervals(&self) -> &[Interval] {
        &self.intervals
    }

    /// pwiz `insert(Interval)`.
    pub fn insert_interval(&mut self, mut interval: Interval) {
        let v = &mut self.intervals;
        // eat any subintervals
        let erase_begin = v.partition_point(|i| i.begin < interval.begin);
        let erase_end = v.partition_point(|i| i.end < interval.end);

        // early exit if interval is already contained in one of the neighboring intervals
        let covers = |i: Option<&Interval>| {
            i.is_some_and(|i| i.begin <= interval.begin && i.end >= interval.end)
        };
        if covers(v.get(erase_begin)) || covers(v.get(erase_end)) {
            return;
        }

        if erase_begin < erase_end {
            v.drain(erase_begin..erase_end);
        }
        let mut insertion_point = erase_begin;

        // eat our left neighbor if it's next to us
        if !v.is_empty() && insertion_point != 0 {
            let left = v[insertion_point - 1];
            // pwiz int arithmetic; MSVC wraps on overflow
            if left.end >= interval.begin.wrapping_sub(1) {
                interval.begin = left.begin;
                v.remove(insertion_point - 1);
                insertion_point -= 1;
            }
        }

        // eat our right neighbor if it's next to us
        if insertion_point < v.len() {
            let right = v[insertion_point];
            if right.begin <= interval.end.wrapping_add(1) {
                interval.end = right.end;
                v.remove(insertion_point);
            }
        }

        v.insert(insertion_point, interval);
    }

    /// pwiz `insert(int)`.
    pub fn insert(&mut self, a: i32) {
        self.insert_interval(Interval::single(a));
    }

    /// pwiz `insert(int, int)`.
    pub fn insert_range(&mut self, a: i32, b: i32) -> Result<()> {
        self.insert_interval(Interval::new(a, b)?);
        Ok(())
    }

    /// pwiz `parse(intervalList)`: whitespace-separated `[a,b]`, `a`, `a-`,
    /// `a-b` tokens. Syntax errors are `runtime_error`s (they fail only the
    /// current file in msconvert).
    pub fn parse(&mut self, interval_list: &str) -> Result<()> {
        // pwiz copies istream_iterator<Interval> output, which reuses one value
        let mut interval = Interval::single(0);
        let mut intervals = Vec::new();
        for token in
            interval_list.split(|c: char| c.is_ascii() && crate::istream::is_space(c as u8))
        {
            if token.is_empty() {
                continue;
            }
            Interval::parse_token(token, &mut interval)?;
            intervals.push(interval);
        }
        for i in intervals {
            self.insert_interval(i);
        }
        Ok(())
    }

    /// pwiz `empty()`.
    pub fn empty(&self) -> bool {
        self.intervals.is_empty()
    }

    /// pwiz `contains(n)`.
    pub fn contains(&self, n: i32) -> bool {
        self.intervals.iter().any(|i| i.contains(n))
    }

    /// True iff no member is greater than `n` (an empty set is bounded by
    /// everything). pwiz: `hasUpperBound(n)`.
    pub fn has_upper_bound(&self, n: i32) -> bool {
        match self.intervals.last() {
            None => true,
            Some(last) => last.end <= n,
        }
    }

    /// pwiz `intervalCount()`.
    pub fn interval_count(&self) -> usize {
        self.intervals.len()
    }

    /// Number of integers in the set. pwiz: `size()`, including its `int`
    /// overflow (`end - begin + 1` wraps, then widens to `size_t`).
    pub fn size(&self) -> usize {
        self.intervals.iter().fold(0usize, |acc, i| {
            acc.wrapping_add(i.end.wrapping_sub(i.begin).wrapping_add(1) as isize as usize)
        })
    }

    /// Iterates the members in increasing order. pwiz: `begin()`/`end()`.
    pub fn iter(&self) -> impl Iterator<Item = i32> + '_ {
        self.intervals.iter().flat_map(|i| i.begin..=i.end)
    }
}

impl fmt::Display for IntegerSet {
    /// pwiz `operator<<(ostream&, const IntegerSet&)`: intervals separated by spaces.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (k, i) in self.intervals.iter().enumerate() {
            if k > 0 {
                f.write_str(" ")?;
            }
            write!(f, "{i}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    // Ported from pwiz/utility/misc/IntegerSetTest.cpp at ed8dc8a.
    use super::*;

    fn intervals(s: &IntegerSet) -> Vec<(i32, i32)> {
        s.intervals().iter().map(|i| (i.begin, i.end)).collect()
    }

    #[test]
    fn instantiation() {
        assert!(Interval::new(2, 1).is_err());
        let s = IntegerSet::single(5);
        assert_eq!(s.size(), 1);
        assert!(s.contains(5));
        let s = IntegerSet::range(2, 5).unwrap();
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![2, 3, 4, 5]);
    }

    #[test]
    fn contains_and_upper_bound() {
        let mut s = IntegerSet::new();
        assert!(s.has_upper_bound(-100));
        s.insert_range(-3, 2).unwrap();
        s.insert(5);
        s.insert_range(8, 9).unwrap();
        s.insert_range(10, i32::MAX).unwrap();
        assert!(s.contains(-3) && s.contains(0) && s.contains(2) && s.contains(5));
        assert!(!s.contains(3) && !s.contains(7) && !s.contains(-4));
        assert!(s.contains(1000));
        assert!(!s.has_upper_bound(1000));
        let s = IntegerSet::range(0, 5).unwrap();
        assert!(s.has_upper_bound(5));
        assert!(!s.has_upper_bound(4));
    }

    #[test]
    fn merge_rules() {
        let mut s = IntegerSet::new();
        s.insert_range(2, 3).unwrap();
        s.insert_range(5, 7).unwrap();
        assert_eq!(intervals(&s), vec![(2, 3), (5, 7)]);
        s.insert(4); // fills the gap: everything merges
        assert_eq!(intervals(&s), vec![(2, 7)]);
        s.insert_range(0, 10).unwrap(); // eats subinterval
        assert_eq!(intervals(&s), vec![(0, 10)]);
        s.insert_range(3, 4).unwrap(); // already contained
        assert_eq!(intervals(&s), vec![(0, 10)]);
        s.insert_range(20, 30).unwrap();
        s.insert_range(11, 19).unwrap();
        assert_eq!(intervals(&s), vec![(0, 30)]);
        s.insert_range(-10, -5).unwrap();
        assert_eq!(intervals(&s), vec![(-10, -5), (0, 30)]);
        s.insert_range(-4, -1).unwrap();
        assert_eq!(intervals(&s), vec![(-10, 30)]);
        assert_eq!(s.size(), 41);
    }

    #[test]
    fn int_overflow_like_pwiz() {
        // end + 1 wraps for an interval ending at INT_MAX, so a right neighbour is not merged
        let mut s = IntegerSet::new();
        s.insert_interval(Interval { begin: 5, end: 3 }); // pwiz "[5,3]" is kept as given
        s.insert_range(10, i32::MAX).unwrap();
        assert_eq!(s.interval_count(), 2);
        // begin - 1 wraps for INT_MIN: no left merge
        let mut s = IntegerSet::new();
        s.insert_range(i32::MIN, -10).unwrap();
        s.insert_range(i32::MIN, i32::MIN).unwrap();
        assert_eq!(intervals(&s), vec![(i32::MIN, -10)]);
        // size() of [0,INT_MAX] overflows int like pwiz
        let s = IntegerSet::range(0, i32::MAX).unwrap();
        assert_eq!(s.size(), i32::MIN as isize as usize);
        assert_eq!(IntegerSet::positive().size(), i32::MAX as usize);
    }

    #[test]
    fn parse_and_print() {
        let s = IntegerSet::parsed(" [-3,2]  5  8-9  10- ").unwrap();
        assert_eq!(intervals(&s), vec![(-3, 2), (5, 5), (8, i32::MAX)]);
        assert_eq!(s.to_string(), "[-3,2] [5,5] 8-");
        let s = IntegerSet::parsed("[0,2] 5-7").unwrap();
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![0, 1, 2, 5, 6, 7]);
        assert_eq!(IntegerSet::parsed("9").unwrap().to_string(), "[9,9]");
        assert_eq!(IntegerSet::parsed("1-").unwrap().to_string(), "1-");
        assert!(IntegerSet::parsed("").unwrap().empty());
        let e = IntegerSet::parsed("1,2").unwrap_err();
        assert_eq!(
            e,
            FilterError::runtime(
                "invalid syntax \"1,2\" for IntegerSet interval; should be [Start,End], Start-End, Start- or just Start, where Start and End are integers"
            )
        );
        assert!(!e.is_user_error());
        assert!(IntegerSet::parsed("[1,2").is_err());
        // "-5" reads as the integer -5
        assert_eq!(
            intervals(&IntegerSet::parsed("-5").unwrap()),
            vec![(-5, -5)]
        );
        // a lone "-" reuses the previous value (pwiz istream_iterator behaviour)
        assert_eq!(intervals(&IntegerSet::parsed("3 -").unwrap()), vec![(3, 3)]);
    }
}
