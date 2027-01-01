//! A shard's objects, each slot's in a table of its own: what is asked of one slot does not walk the others, and no
//! table that grows holds up the shard for long.

use crate::id::{IdMap, ObjectId, SLOTS};
use crate::shard::Object;

pub struct Table {
    slots: Vec<IdMap<Object>>,
    len: usize,
}

impl FromIterator<(ObjectId, Object)> for Table {
    fn from_iter<I: IntoIterator<Item = (ObjectId, Object)>>(all: I) -> Table {
        let mut t = Table { slots: (0..SLOTS).map(|_| IdMap::default()).collect(), len: 0 };
        all.into_iter().for_each(|(id, o)| drop(t.insert(id, o)));
        t
    }
}

impl Table {
    pub fn slot(&self, slot: u16) -> &IdMap<Object> {
        &self.slots[usize::from(slot)]
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn get(&self, id: &ObjectId) -> Option<&Object> {
        self.slot(id.slot()).get(id)
    }

    pub fn get_mut(&mut self, id: &ObjectId) -> Option<&mut Object> {
        self.slots[usize::from(id.slot())].get_mut(id)
    }

    /// Two that are not the same.
    pub fn pair(&mut self, a: &ObjectId, b: &ObjectId) -> [Option<&mut Object>; 2] {
        let of = [a, b].map(|id| usize::from(id.slot()));
        if of[0] == of[1] {
            return self.slots[of[0]].get_disjoint_mut([a, b]);
        }
        let [x, y] = self.slots.get_disjoint_mut(of).expect("two slots");
        [x.get_mut(a), y.get_mut(b)]
    }

    pub fn insert(&mut self, id: ObjectId, o: Object) -> Option<Object> {
        let was = self.slots[usize::from(id.slot())].insert(id, o);
        self.len += usize::from(was.is_none());
        was
    }

    pub fn remove(&mut self, id: &ObjectId) -> Option<Object> {
        let was = self.slots[usize::from(id.slot())].remove(id);
        self.len -= usize::from(was.is_some());
        was
    }

    pub fn iter(&self) -> impl Iterator<Item = (&ObjectId, &Object)> {
        self.slots.iter().flatten()
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut Object> {
        self.slots.iter_mut().flat_map(|s| s.values_mut())
    }
}
