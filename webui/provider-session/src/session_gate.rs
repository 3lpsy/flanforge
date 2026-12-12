#[derive(Default, Debug)]
pub struct SessionGate {
    generation: u64,
    pending_auth: Option<u64>,
}

impl SessionGate {
    pub fn begin_refresh(&mut self) -> Option<u64> {
        if self.pending_auth.is_some() {
            return None;
        }
        self.generation = self.generation.wrapping_add(1);
        Some(self.generation)
    }

    #[must_use]
    pub fn is_current_refresh(&self, generation: u64) -> bool {
        self.pending_auth.is_none() && self.generation == generation
    }

    pub fn begin_auth(&mut self) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.pending_auth = Some(self.generation);
        self.generation
    }

    #[must_use]
    pub fn is_current_auth(&self, generation: u64) -> bool {
        self.pending_auth == Some(generation) && self.generation == generation
    }

    pub fn end_auth(&mut self, generation: u64) {
        if self.is_current_auth(generation) {
            self.pending_auth = None;
        }
    }
}

#[cfg(test)]
mod tests;
