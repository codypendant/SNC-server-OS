//! A shard's objects, each slot's apart from the others' and in parts that stay small: what is asked of one slot does not
//! walk the others, a walk can go on where it was, and no table that grows holds up the shard for long.

use std::iter::once;

use crate::id::{IdMap, ObjectId, SLOTS};
use crate::shard::Object;

/// Objects in a part, on average. One that was not split since the slot had half as many has up to twice that.
const PART: usize = 4096;

pub struct Table {
    /// Of each slot, the first part, which for most is the only one, and how many there are. Every request looks at both.
    first: Vec<IdMap<Object>>,
    parts: Vec<u32>,
    slots: Vec<Slot>,
    len: usize,
}

#[derive(Default)]
struct Slot {
    /// The other parts. They are split one after the other (linear hashing), and never joined.
    more: Vec<IdMap<Object>>,
    len: usize,
    /// How often an object came or went.
    changes: u32,
}

/// Where it is among `n` parts. The maps themselves go by other bits of the hash (`IdHasher`).
fn place(id: &ObjectId, n: usize) -> usize {
    let all = n.next_power_of_two();
    let at = id.hash() as u32 as usize & (all - 1);
    if at < n { at } else { at - all / 2 }
}

impl FromIterator<(ObjectId, Object)> for Table {
    fn from_iter<I: IntoIterator<Item = (ObjectId, Object)>>(all: I) -> Table {
        let first = (0..SLOTS).map(|_| IdMap::default()).collect();
        let slots = (0..SLOTS).map(|_| Slot::default()).collect();
        let mut t = Table { first, parts: vec![1; SLOTS], slots, len: 0 };
        all.into_iter().for_each(|(id, o)| drop(t.insert(id, o)));
        t
    }
}

impl Table {
    fn parts(&self, slot: usize) -> impl Iterator<Item = &IdMap<Object>> {
        once(&self.first[slot]).chain(&self.slots[slot].more)
    }

    fn place(&self, id: &ObjectId) -> (usize, usize) {
        let slot = usize::from(id.slot());
        (slot, if self.parts[slot] == 1 { 0 } else { place(id, self.parts[slot] as usize) })
    }

    fn at(&mut self, (slot, n): (usize, usize)) -> &mut IdMap<Object> {
        if n == 0 { &mut self.first[slot] } else { &mut self.slots[slot].more[n - 1] }
    }

    pub fn slot(&self, slot: u16) -> impl Iterator<Item = (&ObjectId, &Object)> {
        self.parts(slot.into()).flatten()
    }

    /// Of a slot, for a walk in turns; None: there are no more. Each object is in one of them, and stays there for as long
    /// as `changes` stays what it is.
    pub fn part(&self, slot: u16, n: usize) -> Option<impl Iterator<Item = ObjectId>> {
        self.parts(slot.into()).nth(n).map(|p| p.keys().copied())
    }

    pub fn changes(&self, slot: u16) -> u32 {
        self.slots[usize::from(slot)].changes
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn get(&self, id: &ObjectId) -> Option<&Object> {
        let (slot, n) = self.place(id);
        if n == 0 { &self.first[slot] } else { &self.slots[slot].more[n - 1] }.get(id)
    }

    pub fn get_mut(&mut self, id: &ObjectId) -> Option<&mut Object> {
        self.at(self.place(id)).get_mut(id)
    }

    /// Two that are not the same.
    pub fn pair(&mut self, a: &ObjectId, b: &ObjectId) -> [Option<&mut Object>; 2] {
        let (x, y) = (self.place(a), self.place(b));
        if x == y {
            return self.at(x).get_disjoint_mut([a, b]);
        }
        let (p, q) = match (x.1, y.1) {
            (0, 0) => self.first.get_disjoint_mut([x.0, y.0]).expect("two slots").into(),
            (0, _) => (&mut self.first[x.0], &mut self.slots[y.0].more[y.1 - 1]),
            (_, 0) => (&mut self.slots[x.0].more[x.1 - 1], &mut self.first[y.0]),
            _ if x.0 == y.0 => self.slots[x.0].more.get_disjoint_mut([x.1 - 1, y.1 - 1]).expect("two parts").into(),
            _ => {
                let [s, t] = self.slots.get_disjoint_mut([x.0, y.0]).expect("two slots");
                (&mut s.more[x.1 - 1], &mut t.more[y.1 - 1])
            }
        };
        [p.get_mut(a), q.get_mut(b)]
    }

    pub fn insert(&mut self, id: ObjectId, o: Object) -> Option<Object> {
        let at = self.place(&id);
        let was = self.at(at).insert(id, o);
        if was.is_none() {
            self.len += 1;
            let s = &mut self.slots[at.0];
            s.len += 1;
            s.changes = s.changes.wrapping_add(1);
            if s.len > PART * self.parts[at.0] as usize {
                self.split(at.0);
            }
        }
        was
    }

    fn split(&mut self, slot: usize) {
        let new = self.parts[slot] as usize;
        let old = self.at((slot, new - (new + 1).next_power_of_two() / 2));
        let moved = old.extract_if(|id, _| place(id, new + 1) == new).collect();
        self.slots[slot].more.push(moved);
        self.parts[slot] += 1;
    }

    pub fn remove(&mut self, id: &ObjectId) -> Option<Object> {
        let at = self.place(id);
        let was = self.at(at).remove(id);
        if was.is_some() {
            self.len -= 1;
            let s = &mut self.slots[at.0];
            s.len -= 1;
            s.changes = s.changes.wrapping_add(1);
        }
        was
    }

    pub fn iter(&self) -> impl Iterator<Item = (&ObjectId, &Object)> {
        self.first.iter().chain(self.slots.iter().flat_map(|s| &s.more)).flatten()
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut Object> {
        self.first.iter_mut().chain(self.slots.iter_mut().flat_map(|s| &mut s.more)).flat_map(|p| p.values_mut())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::id::Minter;

    /// However many there are or were: what one turn of a walk goes through is the same for the first part and the last.
    #[test]
    fn a_walk_in_turns_finds_each_once_and_no_turn_is_long() {
        const MANY: usize = 20_000;
        let mut minter = Minter::new(1);
        let mut ids = std::iter::repeat_with(|| minter.next()).filter(|id| id.slot() == 7);
        let (mut t, mut all) = (Table::from_iter([]), BTreeSet::new());
        let walk = |t: &Table, all: &BTreeSet<ObjectId>| {
            let (mut seen, mut n) = (Vec::new(), 0);
            while let Some(ids) = t.part(7, n) {
                seen.extend(ids);
                n += 1;
            }
            assert_eq!((seen.len(), t.len()), (all.len(), all.len()));
            assert_eq!(&seen.into_iter().collect::<BTreeSet<_>>(), all);
            assert!(t.parts(7).all(|p| p.len() < 3 * PART && p.capacity() < 8 * PART), "after {n}");
            n
        };
        for n in 1..=MANY {
            let id = ids.next().unwrap();
            assert!(t.insert(id, Object::default()).is_none() && t.get(&id).is_some());
            all.insert(id);
            if n.is_power_of_two() || n == MANY {
                assert_eq!(walk(&t, &all), n.div_ceil(PART));
            }
        }
        // Few are left, and far apart.
        let few = all.iter().copied().nth(MANY / 1000).unwrap();
        for id in all.split_off(&few) {
            assert!(t.remove(&id).is_some() && t.get(&id).is_none());
        }
        assert_eq!(walk(&t, &all), MANY.div_ceil(PART));
    }

    #[test]
    fn two_are_found_wherever_they_are() {
        let mut minter = Minter::new(1);
        let ids: Vec<_> = std::iter::repeat_with(|| minter.next()).filter(|id| id.slot() < 2).take(7 * PART).collect();
        let mut t: Table = ids.iter().map(|id| (*id, Object::default())).collect();
        ids.iter().zip(1..).for_each(|(id, n)| t.get_mut(id).unwrap().version = n);
        let mut places = BTreeSet::new();
        for (n, a) in ids.iter().enumerate() {
            let m = (n * 7 + 1) % ids.len();
            if m != n {
                places.insert((t.place(a), t.place(&ids[m])));
                let found = t.pair(a, &ids[m]).map(|o| o.unwrap().version);
                assert_eq!(found, [n as u64 + 1, m as u64 + 1]);
            }
        }
        assert_eq!(places.len(), 64, "each of 8 parts with each");
    }
}
