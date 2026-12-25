use super::*;

#[cfg(test)]
mod tests;

const MAX_PREFIX: usize = 256;

#[derive(Default)]
pub(in crate::app::reading_pair::anchors) struct SpreadCache {
    inputs: Vec<(PortKey, Bounds<Pixels>, Point<Pixels>)>,
    placed: Vec<Point<Pixels>>,
}

impl SpreadCache {
    #[allow(dead_code)]
    pub(super) fn apply(&mut self, ports: &mut [Port]) -> usize {
        self.apply_inner(ports, None)
    }

    pub(super) fn apply_keyed(&mut self, ports: &mut [Port], keys: &[PortKey]) -> usize {
        self.apply_inner(ports, Some(keys))
    }

    fn apply_inner(&mut self, ports: &mut [Port], keys: Option<&[PortKey]>) -> usize {
        let ordered = ordered_paper_indices(ports, keys);
        let limit = ordered.len().min(MAX_PREFIX);
        let mut reused = 0;
        for &index in ordered.iter().take(limit) {
            let port = &ports[index];
            let key = keys
                .and_then(|keys| keys.get(index))
                .cloned()
                .unwrap_or_else(|| PortKey::fallback(&port.endpoint));
            let Some((prior_key, bounds, center)) = self.inputs.get(reused) else {
                break;
            };
            if (prior_key, bounds, center) != (&key, &port.bounds, &port.center) {
                break;
            }
            reused += 1;
        }
        for (offset, &index) in ordered.iter().take(reused).enumerate() {
            ports[index].center = self.placed[offset];
        }
        self.inputs.truncate(reused);
        self.placed.truncate(reused);
        if reused == ordered.len() {
            return reused;
        }
        if limit > self.inputs.capacity().min(self.placed.capacity()) {
            let extra = limit.next_power_of_two() - reused;
            self.inputs.reserve_exact(extra);
            self.placed.reserve_exact(extra);
        }
        let changed = &ordered[reused..limit];
        self.inputs.extend(changed.iter().map(|&index| {
            let port = &ports[index];
            let key = keys
                .and_then(|keys| keys.get(index))
                .cloned()
                .unwrap_or_else(|| PortKey::fallback(&port.endpoint));
            (key, port.bounds, port.center)
        }));
        spread_ordered_indices(ports, changed, &mut self.placed);
        if ordered.len() > limit {
            let mut placed = Vec::with_capacity(ordered.len() - reused);
            placed.extend_from_slice(&self.placed);
            spread_ordered_indices(ports, &ordered[limit..], &mut placed);
        }
        reused
    }
}
