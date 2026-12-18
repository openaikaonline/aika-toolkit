//! Dependency ordering for modules.
//!
//! Kahn's algorithm with a priority key `(order, id)`: deterministic order
//! across runs, dependencies always before dependents, cycles reported with
//! the offending ids.

use super::ModuleManifest;
use crate::error::ScriptError;
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Debug, Default)]
pub struct ModuleGraph;

impl ModuleGraph {
    /// Returns module ids in initialization order.
    pub fn sort(
        &self,
        manifests: &BTreeMap<String, ModuleManifest>,
    ) -> Result<Vec<String>, ScriptError> {
        let mut in_degree: HashMap<&str, usize> =
            manifests.keys().map(|id| (id.as_str(), 0)).collect();
        let mut dependents: HashMap<&str, Vec<&str>> = HashMap::new();
        for (id, manifest) in manifests {
            for dependency in manifest.requires.keys() {
                if !manifests.contains_key(dependency) {
                    return Err(ScriptError::config(format!(
                        "module {id:?} requires missing module {dependency:?}"
                    )));
                }
                *in_degree.get_mut(id.as_str()).expect("id present") += 1;
                dependents
                    .entry(dependency.as_str())
                    .or_default()
                    .push(id.as_str());
            }
        }

        // Ready set ordered by (order, id).
        let mut ready: BTreeSet<(i64, String)> = manifests
            .iter()
            .filter(|(id, _)| in_degree[id.as_str()] == 0)
            .map(|(id, m)| (m.module.order, id.clone()))
            .collect();

        let mut sorted = Vec::with_capacity(manifests.len());
        while let Some((_, id)) = ready.pop_first() {
            sorted.push(id.clone());
            if let Some(children) = dependents.get(id.as_str()) {
                for child in children {
                    let degree = in_degree.get_mut(child).expect("known child");
                    *degree -= 1;
                    if *degree == 0 {
                        let order = manifests[*child].module.order;
                        ready.insert((order, child.to_string()));
                    }
                }
            }
        }

        if sorted.len() != manifests.len() {
            let mut cycle: Vec<String> = manifests
                .keys()
                .filter(|id| !sorted.contains(id))
                .cloned()
                .collect();
            cycle.sort();
            return Err(ScriptError::config(format!(
                "dependency cycle involving modules: {}",
                cycle.join(", ")
            )));
        }
        Ok(sorted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(id: &str, order: i64, requires: &[&str]) -> ModuleManifest {
        let requires = requires
            .iter()
            .map(|dep| format!("{dep} = \"*\"\n"))
            .collect::<String>();
        ModuleManifest::from_toml_str(&format!(
            "[module]\nid = \"{id}\"\nname = \"{id}\"\nversion = \"0.1.0\"\norder = {order}\n[requires]\n{requires}"
        ))
        .unwrap()
    }

    #[test]
    fn sorts_dependencies_first() {
        let mut manifests = BTreeMap::new();
        for m in [manifest("app", 0, &["lib"]), manifest("lib", 100, &[])] {
            manifests.insert(m.id().to_string(), m);
        }
        let sorted = ModuleGraph.sort(&manifests).unwrap();
        assert_eq!(sorted, vec!["lib", "app"]);
    }

    #[test]
    fn respects_order_key_between_independent_modules() {
        let mut manifests = BTreeMap::new();
        for m in [manifest("b", 20, &[]), manifest("a", 10, &[])] {
            manifests.insert(m.id().to_string(), m);
        }
        assert_eq!(ModuleGraph.sort(&manifests).unwrap(), vec!["a", "b"]);
    }

    #[test]
    fn detects_cycles() {
        let mut manifests = BTreeMap::new();
        for m in [manifest("x", 0, &["y"]), manifest("y", 0, &["x"])] {
            manifests.insert(m.id().to_string(), m);
        }
        let err = ModuleGraph.sort(&manifests).unwrap_err();
        assert!(err.message.contains("cycle"));
        assert!(err.message.contains("x") && err.message.contains("y"));
    }

    #[test]
    fn reports_missing_dependency() {
        let mut manifests = BTreeMap::new();
        let m = manifest("solo", 0, &["ghost"]);
        manifests.insert(m.id().to_string(), m);
        let err = ModuleGraph.sort(&manifests).unwrap_err();
        assert!(err.message.contains("ghost"));
    }
}
