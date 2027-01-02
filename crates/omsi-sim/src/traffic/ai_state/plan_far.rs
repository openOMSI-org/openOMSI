use super::*;

const FAR_LANES: usize = 200;

impl AiState {
    /// Decide the way of a vehicle without a route for `reach` metres, over lanes that are `on`
    /// its track wherever one leads on.
    pub fn plan_far(&mut self, net: &Network, reach: f32, on: impl Fn(usize) -> bool) {
        let mut last = self.lane;
        let mut dist = net.lanes[last].length() - self.s;
        let mut leaves = false;
        for l in self.upcoming() {
            leaves |= on(last) && !on(l) && net.lanes[last].next.iter().any(|&n| on(n));
            dist += net.lanes[l].length();
            last = l;
        }
        if dist >= reach && !leaves {
            return;
        }
        let mut plan: Vec<usize> = self.upcoming().collect();
        if leaves {
            plan.clear();
            last = self.lane;
            dist = net.lanes[last].length() - self.s;
        }
        while dist < reach && plan.len() < FAR_LANES {
            let kept = net.lanes[last].next.iter().copied().find(|&n| on(n));
            let Some(n) = kept.or_else(|| self.choose_after(net, last, &plan)) else {
                break;
            };
            dist += net.lanes[n].length();
            plan.push(n);
            last = n;
        }
        self.planned_next = plan.first().copied();
        self.ahead = plan.into_iter().skip(1).collect();
    }
}
