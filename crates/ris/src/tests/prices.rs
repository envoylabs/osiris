use super::*;

fn price(usd: f64) -> Price {
    Price::try_from(usd).unwrap()
}

/// A price is for a million tokens, and a cost is to the nearest
/// billionth of a dollar.
#[test]
fn tokens_cost_their_price_for_each_million() {
    assert_eq!(price(3.0).of(1_000_000), 3_000_000_000);
    assert_eq!(price(0.3).of(1_000_000), 300_000_000);
    assert_eq!(price(0.3).of(1), 300);
    // 0.0375 dollars a million is 37.5 billionths a token.
    assert_eq!(price(0.0375).of(1), 38);
    assert_eq!(price(0.0375).of(2), 75);
    assert_eq!(price(0.0).of(5_000_000), 0);
    assert_eq!(price(75.0).of(0), 0);
}

/// A price below nought, or one that is no number, is refused.
#[test]
fn a_price_is_nought_or_more() {
    assert!(Price::try_from(-0.01).is_err());
    assert!(Price::try_from(f64::NAN).is_err());
    assert!(Price::try_from(f64::INFINITY).is_err());
    assert_eq!(f64::from(price(1.25)), 1.25);
}

/// A model's prices cost each kind at its own price.
#[test]
fn each_kind_costs_its_own_price() {
    let prices = KindPrices {
        input: price(1.0),
        output: price(5.0),
        cache_read: price(0.1),
        cache_write: price(2.0),
    };
    let cost = prices.of(Kinds {
        input: 1_000_000,
        output: 2_000_000,
        cache_read: 10_000_000,
        cache_write: 500_000,
    });
    let expected = Kinds {
        input: 1_000_000_000,
        output: 10_000_000_000,
        cache_read: 1_000_000_000,
        cache_write: 1_000_000_000,
    };
    assert_eq!(cost, expected);
    assert_eq!(cost.plus(cost).total(), 26_000_000_000);
}
