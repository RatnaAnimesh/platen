//! How many of a product to have made, and what that comes to in the numbers its maker was quoted.

use crate::project::Item;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Money is in whatever currency the numbers were typed in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Order {
    /// Pieces, by the name of the colour and then of the size.
    pub count: BTreeMap<String, BTreeMap<String, u32>>,
    /// One garment with nothing on it.
    pub blank: f64,
    /// Printing one.
    pub print: f64,
    /// What is paid once however many there are: screens, setting up, delivery.
    pub once: f64,
    /// What one is sold for.
    pub price: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sums {
    pub pieces: u32,
    pub cost: f64,
    /// Cost of one, with its share of what is paid once.
    pub each: f64,
    /// Left over when all are sold.
    pub left: f64,
    /// How many have to be sold before it has paid for itself, if it ever does.
    pub even: Option<u32>,
}

impl Order {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn of(&self, colour: &str, size: &str) -> u32 {
        self.count.get(colour).and_then(|c| c.get(size)).copied().unwrap_or(0)
    }

    pub fn set(&mut self, colour: &str, size: &str, n: u32) {
        self.count.entry(colour.into()).or_default().insert(size.into(), n);
        self.count.values_mut().for_each(|c| c.retain(|_, n| *n > 0));
        self.count.retain(|_, c| !c.is_empty());
    }

    pub fn sums(&self, pieces: u32) -> Sums {
        let n = f64::from(pieces);
        let cost = if pieces == 0 { 0.0 } else { n * (self.blank + self.print) + self.once };
        let even = (self.price > 0.0 && cost <= n * self.price && pieces > 0)
            .then(|| (cost / self.price - 1e-9).ceil().max(0.0) as u32);
        Sums { pieces, cost, each: cost / n.max(1.0), left: n * self.price - cost, even }
    }
}

/// Pieces of this product in the colours and sizes it still comes in.
pub fn pieces(item: &Item) -> u32 {
    let sizes = item.product().sizes;
    item.lineup.iter().flat_map(|d| sizes.iter().map(|s| item.order.of(&d.name, s.name))).fold(0, u32::saturating_add)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::products::find;

    #[test]
    fn a_run_is_added_up_from_what_is_still_on_offer() {
        let mut item = Item::new(find("hoodie").unwrap());
        item.lineup = item.product().colors[..2].iter().map(Into::into).collect();
        let (a, b) = (item.lineup[0].name.clone(), item.lineup[1].name.clone());
        item.order = Order { blank: 14.0, print: 6.0, once: 50.0, price: 40.0, ..Order::default() };
        item.order.set(&a, "M", 6);
        item.order.set(&b, "L", 4);
        let s = item.order.sums(pieces(&item));
        assert_eq!((s.pieces, s.cost, s.each, s.left, s.even), (10, 250.0, 25.0, 150.0, Some(7)));

        item.lineup.remove(1);
        assert_eq!(pieces(&item), 6, "a colour that is no longer sold is not ordered");
        item.order.set(&a, "M", 0);
        item.order.set(&b, "L", 0);
        assert!(item.order.count.is_empty());
        let none = item.order.sums(pieces(&item));
        assert_eq!((none.cost, none.each, none.left, none.even), (0.0, 0.0, 0.0, None));

        let dear = Order { blank: 30.0, price: 20.0, ..Order::default() };
        assert_eq!((dear.sums(3).left, dear.sums(3).even), (-30.0, None));
    }
}
