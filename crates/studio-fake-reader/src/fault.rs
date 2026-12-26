use std::time::Duration;

/// A failure the fake reader can be asked to produce.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Sends the headers and this many body bytes, then closes the connection.
    CutResponseAt(usize),
    /// Reads this many request body bytes, then closes the connection without
    /// a reply.
    CutRequestAt(usize),
    /// `/api/files` lists every file with its size plus this many bytes.
    WrongListedSize(i64),
    /// Waits this long before answering. Other requests wait too.
    Slow(Duration),
    /// Answers with this status code and a plain text body instead.
    Status(u16),
    /// Writes fail as on a full card: `/upload` and `/mkdir`.
    DiskFull,
    /// `/api/status` sends serial "Not found".
    SerialNotFound,
    /// `/api/status` leaves out `deviceId`, even with `?plugin=`.
    MissingDeviceId,
}

impl Fault {
    fn applies_to(&self, path: &str) -> bool {
        match self {
            Fault::WrongListedSize(_) => path == "/api/files",
            Fault::SerialNotFound | Fault::MissingDeviceId => path == "/api/status",
            Fault::DiskFull => path == "/upload" || path == "/mkdir",
            _ => true,
        }
    }
}

/// A fault and the requests it applies to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FaultRule {
    fault: Fault,
    path: Option<String>,
    times: Option<u32>,
}

impl FaultRule {
    /// Applies `fault` to every request it fits, until cleared.
    pub fn new(fault: Fault) -> Self {
        Self {
            fault,
            path: None,
            times: None,
        }
    }

    /// Only requests to this path, without the query, such as "/upload".
    pub fn on(mut self, path: &str) -> Self {
        self.path = Some(path.to_owned());
        self
    }

    /// Only the next `n` requests it applies to.
    pub fn times(mut self, n: u32) -> Self {
        self.times = Some(n);
        self
    }
}

impl From<Fault> for FaultRule {
    fn from(fault: Fault) -> Self {
        Self::new(fault)
    }
}

/// Takes the faults for one request and uses up their counts.
pub(crate) fn take_faults(rules: &mut Vec<FaultRule>, path: &str) -> Vec<Fault> {
    let mut faults = Vec::new();
    rules.retain_mut(|rule| {
        let fits = rule.path.as_deref().is_none_or(|p| p == path) && rule.fault.applies_to(path);
        if !fits {
            return true;
        }
        faults.push(rule.fault.clone());
        match &mut rule.times {
            Some(n) => {
                *n -= 1;
                *n > 0
            }
            None => true,
        }
    });
    faults
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counted_rule_is_used_up() {
        let mut rules = vec![FaultRule::new(Fault::Status(500)).on("/upload").times(1)];
        assert!(take_faults(&mut rules, "/api/status").is_empty());
        assert_eq!(take_faults(&mut rules, "/upload"), vec![Fault::Status(500)]);
        assert!(take_faults(&mut rules, "/upload").is_empty());
    }

    #[test]
    fn rule_skips_requests_it_does_not_fit() {
        let mut rules = vec![FaultRule::new(Fault::SerialNotFound).times(1)];
        assert!(take_faults(&mut rules, "/api/files").is_empty());
        assert_eq!(
            take_faults(&mut rules, "/api/status"),
            vec![Fault::SerialNotFound]
        );
    }
}
