// Ported from microsoft/STL stl/inc/algorithm (_Sort_unchecked, _Insertion_sort_unchecked,
// _Med3_unchecked, _Guess_median_unchecked, _Partition_by_pivot_unchecked,
// _Partition_by_median_guess_unchecked, _Sort_heap_unchecked) and stl/inc/__msvc_heap_algorithms.hpp
// (_Push_heap_by_index, _Pop_heap_hole_by_index, _Pop_heap_hole_unchecked, _Pop_heap_unchecked,
// _Make_heap_unchecked) at commit 7581ffdf333eb8d85f5daf254687a0cc332f9336.
// Copyright (c) Microsoft Corporation. SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception. See NOTICE.

//! MSVC's `std::sort`, so element order among equal keys matches the Windows
//! msconvert oracle (pwiz `SpectrumList_Sorter` uses `std::sort`).
//!
//! Introsort: insertion sort for ranges of at most 32 elements, Tukey's
//! ninther median guess above 40, a three-way "fat" partition, and heap sort
//! once `ideal` (starting at the range length, multiplied by 3/4 per
//! partition) reaches 0. `less` may be any boolean predicate; like MSVC this
//! never reads outside the slice for a strict weak order, and the port keeps
//! MSVC's comparison sequence exactly.
//!
//! Verified against the verbatim MSVC functions compiled with g++
//! (`crates/filters/tools/msvc_sort_reference.cpp`, fixture
//! `crates/filters/tests/fixtures/msvc_sort.txt`).

/// `_ISORT_MAX`.
const ISORT_MAX: usize = 32;

/// `std::sort(v.begin(), v.end(), less)` as compiled by MSVC.
pub fn msvc_sort<T: Copy>(v: &mut [T], less: &mut dyn FnMut(&T, &T) -> bool) {
    let n = v.len();
    sort_unchecked(v, 0, n, n as isize, less);
}

/// `_Sort_unchecked(first, last, ideal, pred)` (exposed for tests of the heap fallback).
pub(crate) fn sort_unchecked<T: Copy>(
    v: &mut [T],
    mut first: usize,
    mut last: usize,
    mut ideal: isize,
    less: &mut dyn FnMut(&T, &T) -> bool,
) {
    loop {
        if last - first <= ISORT_MAX {
            insertion_sort_unchecked(v, first, last, less);
            return;
        }
        if ideal <= 0 {
            // heap sort if too many divisions
            make_heap_unchecked(v, first, last, less);
            sort_heap_unchecked(v, first, last, less);
            return;
        }
        // divide and conquer by quicksort
        let (mid_first, mid_second) = partition_by_median_guess_unchecked(v, first, last, less);
        ideal = (ideal >> 1) + (ideal >> 2); // allow 1.5 log2(N) divisions
        if mid_first - first < last - mid_second {
            // loop on second half
            sort_unchecked(v, first, mid_first, ideal, less);
            first = mid_second;
        } else {
            // loop on first half
            sort_unchecked(v, mid_second, last, ideal, less);
            last = mid_first;
        }
    }
}

/// `_Insertion_sort_unchecked`.
fn insertion_sort_unchecked<T: Copy>(
    v: &mut [T],
    first: usize,
    last: usize,
    less: &mut dyn FnMut(&T, &T) -> bool,
) {
    if first == last {
        return;
    }
    let mut mid = first + 1;
    while mid != last {
        let mut hole = mid;
        let val = v[mid];
        if less(&val, &v[first]) {
            // found new earliest element, move to front
            v.copy_within(first..mid, first + 1);
            v[first] = val;
        } else {
            // look for insertion point after first
            let mut prev = hole - 1;
            while less(&val, &v[prev]) {
                v[hole] = v[prev]; // move hole down
                hole = prev;
                prev -= 1;
            }
            v[hole] = val; // insert element in hole
        }
        mid += 1;
    }
}

/// `_Med3_unchecked`: sort median of three elements to middle.
fn med3_unchecked<T: Copy>(
    v: &mut [T],
    first: usize,
    mid: usize,
    last: usize,
    less: &mut dyn FnMut(&T, &T) -> bool,
) {
    if less(&v[mid], &v[first]) {
        v.swap(mid, first);
    }
    if less(&v[last], &v[mid]) {
        // swap middle and last, then test first again
        v.swap(last, mid);
        if less(&v[mid], &v[first]) {
            v.swap(mid, first);
        }
    }
}

/// `_Guess_median_unchecked` (`last` is inclusive here, as in MSVC's caller).
fn guess_median_unchecked<T: Copy>(
    v: &mut [T],
    first: usize,
    mid: usize,
    last: usize,
    less: &mut dyn FnMut(&T, &T) -> bool,
) {
    let count = last - first;
    if 40 < count {
        // Tukey's ninther
        let step = (count + 1) >> 3;
        let two_step = step << 1;
        med3_unchecked(v, first, first + step, first + two_step, less);
        med3_unchecked(v, mid - step, mid, mid + step, less);
        med3_unchecked(v, last - two_step, last - step, last, less);
        med3_unchecked(v, first + step, mid, last - step, less);
    } else {
        med3_unchecked(v, first, mid, last, less);
    }
}

/// `_Partition_by_median_guess_unchecked` + `_Partition_by_pivot_unchecked`:
/// returns the range `[pfirst, plast)` of elements equal to the pivot.
fn partition_by_median_guess_unchecked<T: Copy>(
    v: &mut [T],
    first: usize,
    last: usize,
    less: &mut dyn FnMut(&T, &T) -> bool,
) -> (usize, usize) {
    let mid = first + ((last - first) >> 1);
    guess_median_unchecked(v, first, mid, last - 1, less);

    let mut pfirst = mid;
    let mut plast = pfirst + 1;

    while first < pfirst && !less(&v[pfirst - 1], &v[pfirst]) && !less(&v[pfirst], &v[pfirst - 1]) {
        pfirst -= 1;
    }
    while plast < last && !less(&v[plast], &v[pfirst]) && !less(&v[pfirst], &v[plast]) {
        plast += 1;
    }

    let mut gfirst = plast;
    let mut glast = pfirst;

    loop {
        // partition
        while gfirst < last {
            if less(&v[pfirst], &v[gfirst]) {
                // continue
            } else if less(&v[gfirst], &v[pfirst]) {
                break;
            } else if plast != gfirst {
                v.swap(plast, gfirst);
                plast += 1;
            } else {
                plast += 1;
            }
            gfirst += 1;
        }

        while first < glast {
            let glast_prev = glast - 1;
            if less(&v[glast_prev], &v[pfirst]) {
                // continue
            } else if less(&v[pfirst], &v[glast_prev]) {
                break;
            } else {
                pfirst -= 1;
                if pfirst != glast_prev {
                    v.swap(pfirst, glast_prev);
                }
            }
            glast -= 1;
        }

        if glast == first && gfirst == last {
            return (pfirst, plast);
        }

        if glast == first {
            // no room at bottom, rotate pivot upward
            if plast != gfirst {
                v.swap(pfirst, plast);
            }
            plast += 1;
            v.swap(pfirst, gfirst);
            pfirst += 1;
            gfirst += 1;
        } else if gfirst == last {
            // no room at top, rotate pivot downward
            glast -= 1;
            pfirst -= 1;
            if glast != pfirst {
                v.swap(glast, pfirst);
            }
            plast -= 1;
            v.swap(pfirst, plast);
        } else {
            glast -= 1;
            v.swap(gfirst, glast);
            gfirst += 1;
        }
    }
}

/// `_Push_heap_by_index`: percolate `hole` up to `top` or where `val` belongs.
fn push_heap_by_index<T: Copy>(
    v: &mut [T],
    first: usize,
    mut hole: usize,
    top: usize,
    val: T,
    less: &mut dyn FnMut(&T, &T) -> bool,
) {
    // (hole - 1) >> 1 with signed arithmetic: hole == 0 never passes `top < hole`
    let parent = |h: usize| (h as isize - 1) >> 1;
    let mut idx = parent(hole);
    while top < hole && less(&v[first + idx as usize], &val) {
        // move hole up to parent
        v[first + hole] = v[first + idx as usize];
        hole = idx as usize;
        idx = parent(hole);
    }
    v[first + hole] = val; // drop val into final hole
}

/// `_Pop_heap_hole_by_index`: percolate `hole` to `bottom`, then push `val`.
fn pop_heap_hole_by_index<T: Copy>(
    v: &mut [T],
    first: usize,
    mut hole: usize,
    bottom: usize,
    val: T,
    less: &mut dyn FnMut(&T, &T) -> bool,
) {
    let top = hole;
    let mut idx = hole;
    let max_sequence_non_leaf = (bottom - 1) >> 1;
    while idx < max_sequence_non_leaf {
        // move hole down to larger child
        idx = 2 * idx + 2;
        if less(&v[first + idx], &v[first + idx - 1]) {
            idx -= 1;
        }
        v[first + hole] = v[first + idx];
        hole = idx;
    }
    if idx == max_sequence_non_leaf && bottom.is_multiple_of(2) {
        // only child at bottom, move hole down to it
        v[first + hole] = v[first + bottom - 1];
        hole = bottom - 1;
    }
    push_heap_by_index(v, first, hole, top, val, less);
}

/// `_Make_heap_unchecked`.
fn make_heap_unchecked<T: Copy>(
    v: &mut [T],
    first: usize,
    last: usize,
    less: &mut dyn FnMut(&T, &T) -> bool,
) {
    let bottom = last - first;
    let mut hole = bottom >> 1;
    while hole > 0 {
        // reheap top half, bottom to top
        hole -= 1;
        let val = v[first + hole];
        pop_heap_hole_by_index(v, first, hole, bottom, val, less);
    }
}

/// `_Sort_heap_unchecked` with `_Pop_heap_unchecked`/`_Pop_heap_hole_unchecked` inlined.
fn sort_heap_unchecked<T: Copy>(
    v: &mut [T],
    first: usize,
    mut last: usize,
    less: &mut dyn FnMut(&T, &T) -> bool,
) {
    while last - first >= 2 {
        // pop *first to *(last - 1) and reheap
        let dest = last - 1;
        let val = v[dest];
        v[dest] = v[first];
        pop_heap_hole_by_index(v, first, 0, dest - first, val, less);
        last -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cases and expected orders produced by the verbatim MSVC code
    /// (`tools/msvc_sort_reference.cpp`): `case <name> <ideal|-> <keys>` /
    /// `<name> <indices>`; key `x` = missing scan time (pwiz's comparator
    /// then returns false).
    const FIXTURE: &str = include_str!("../tests/fixtures/msvc_sort.txt");

    #[test]
    fn matches_msvc_reference() {
        let mut lines = FIXTURE
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty());
        let mut cases = 0;
        while let (Some(case), Some(expected)) = (lines.next(), lines.next()) {
            let mut t = case.split_whitespace();
            assert_eq!(t.next(), Some("case"));
            let name = t.next().unwrap();
            let ideal = t.next().unwrap();
            let keys: Vec<Option<f64>> = t
                .map(|k| {
                    if k == "x" {
                        None
                    } else {
                        Some(k.parse().unwrap())
                    }
                })
                .collect();
            let mut e = expected.split_whitespace();
            assert_eq!(e.next(), Some(name));
            let expected: Vec<usize> = e.map(|i| i.parse().unwrap()).collect();

            let mut idx: Vec<usize> = (0..keys.len()).collect();
            let mut less = |a: &usize, b: &usize| match (keys[*a], keys[*b]) {
                (Some(x), Some(y)) => x < y,
                _ => false,
            };
            let n = idx.len();
            let ideal = if ideal == "-" {
                n as isize
            } else {
                ideal.parse().unwrap()
            };
            sort_unchecked(&mut idx, 0, n, ideal, &mut less);
            assert_eq!(idx, expected, "case {name}");
            cases += 1;
        }
        assert!(cases >= 10);
    }

    #[test]
    fn sorts() {
        let mut v = vec![5, 3, 9, 1, 1, 0, 7, 3, 2, 8, 6, 4, 4];
        v.extend((0..200).map(|i| (i * 7919) % 101));
        let mut expected = v.clone();
        expected.sort();
        msvc_sort(&mut v, &mut |a, b| a < b);
        assert_eq!(v, expected);
    }
}
