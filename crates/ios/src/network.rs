#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Path {
    pub satisfied: bool,
    pub interfaces: Vec<String>,
}

pub fn matters(before: Option<&Path>, now: &Path) -> bool {
    let Some(before) = before else {
        return false;
    };
    now.satisfied && (!before.satisfied || before.interfaces != now.interfaces)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(satisfied: bool, interfaces: &[&str]) -> Path {
        Path {
            satisfied,
            interfaces: interfaces.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    #[test]
    fn a_new_interface_or_the_network_coming_back_matters() {
        let wifi = path(true, &["en0"]);
        let cellular = path(true, &["pdp_ip0"]);
        let none = path(false, &[]);
        assert!(matters(Some(&wifi), &cellular));
        assert!(matters(Some(&cellular), &wifi));
        assert!(matters(Some(&none), &wifi));
        assert!(matters(Some(&path(false, &["en0"])), &wifi));
        assert!(matters(Some(&wifi), &path(true, &["utun4", "en0"])));
    }

    #[test]
    fn the_first_report_losing_the_network_or_the_same_path_doesnt() {
        let wifi = path(true, &["en0"]);
        assert!(!matters(None, &wifi));
        assert!(!matters(Some(&wifi), &path(false, &[])));
        assert!(!matters(Some(&wifi), &wifi.clone()));
        assert!(!matters(Some(&path(false, &[])), &path(false, &[])));
    }
}
