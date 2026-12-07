//! How much of each rider is drawn: the nearest in full detail, more with a
//! cheaper body and no shadow of their own, up to a cap, and nobody past it.

/// How much of a rider is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// The full body, in the shadow maps too.
    Full,
    /// The coarse body, with only a blob under it.
    Coarse,
    /// Not drawn.
    Out,
}

/// What a quality draws.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// Riders in full detail, you included.
    pub full: usize,
    /// Metres within which a rider can be in full detail.
    pub range: f64,
    /// Riders drawn at all, you included.
    pub cap: usize,
}

/// The tier of each rider, given how far each is from you (`None`: not in
/// view). The first is you, always in full detail. Nearer riders are
/// chosen first; a tie goes to the one earlier in the list.
pub fn assign(distances: &[Option<f64>], limits: Limits) -> Vec<Tier> {
    let mut tiers = vec![Tier::Out; distances.len()];
    if tiers.is_empty() {
        return tiers;
    }
    tiers[0] = Tier::Full;
    let mut order: Vec<usize> = (1..distances.len())
        .filter(|&i| distances[i].is_some())
        .collect();
    order.sort_by(|&a, &b| distances[a].unwrap().total_cmp(&distances[b].unwrap()));
    let (mut drawn, mut full) = (1, 1);
    for i in order {
        if drawn >= limits.cap {
            break;
        }
        drawn += 1;
        if full < limits.full && distances[i].unwrap() <= limits.range {
            full += 1;
            tiers[i] = Tier::Full;
        } else {
            tiers[i] = Tier::Coarse;
        }
    }
    tiers
}

#[cfg(test)]
mod tests {
    use super::*;
    use Tier::*;

    const LIMITS: Limits = Limits {
        full: 3,
        range: 150.0,
        cap: 5,
    };

    #[test]
    fn the_nearest_are_full_and_the_rest_coarse() {
        let d = [Some(0.0), Some(40.0), Some(10.0), Some(20.0), Some(30.0)];
        assert_eq!(assign(&d, LIMITS), [Full, Coarse, Full, Full, Coarse]);
    }

    #[test]
    fn full_detail_stops_at_its_range() {
        let d = [Some(0.0), Some(200.0), Some(151.0), Some(150.0)];
        assert_eq!(assign(&d, LIMITS), [Full, Coarse, Coarse, Full]);
    }

    #[test]
    fn nobody_past_the_cap_and_the_farthest_go_first() {
        let d: Vec<Option<f64>> = (0..10).map(|i| Some(i as f64 * 5.0)).collect();
        let t = assign(&d, LIMITS);
        assert_eq!(t.iter().filter(|&&t| t != Out).count(), 5);
        assert_eq!(&t[..5], [Full, Full, Full, Coarse, Coarse]);
        assert!(t[5..].iter().all(|&t| t == Out));
    }

    #[test]
    fn you_are_always_drawn_in_full_and_riders_out_of_view_are_not() {
        let tight = Limits {
            full: 1,
            range: 10.0,
            cap: 1,
        };
        let d = [Some(0.0), Some(1.0), None];
        assert_eq!(assign(&d, tight), [Full, Out, Out]);
        assert_eq!(assign(&[Some(99999.0)], tight), [Full]);
        assert!(assign(&[], tight).is_empty());
        let d = [Some(0.0), None, Some(5.0)];
        assert_eq!(assign(&d, LIMITS), [Full, Out, Full]);
    }
}
