use serde::Serialize;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct TableRef {
    pub schema: String,
    pub name: String,
}

impl TableRef {
    pub fn new(schema: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            schema: schema.into(),
            name: name.into(),
        }
    }

    pub fn display_name(&self) -> String {
        format!("{}.{}", self.schema, self.name)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub is_nullable: bool,
    pub default: Option<String>,
    pub is_primary_key: bool,
    pub ordinal_position: i16,
}

#[derive(Debug, Clone, Serialize)]
pub struct Table {
    pub id: TableRef,
    pub columns: Vec<ColumnInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ForeignKeyEdge {
    pub constraint_name: String,
    pub from_table: TableRef,
    pub from_columns: Vec<String>,
    pub to_table: TableRef,
    pub to_columns: Vec<String>,
    pub on_delete: String,
    pub on_update: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TableView {
    pub table: Table,
    pub outbound_fks: Vec<ForeignKeyEdge>,
    pub inbound_fks: Vec<ForeignKeyEdge>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SchemaGraph {
    pub tables: Vec<Table>,
    pub foreign_keys: Vec<ForeignKeyEdge>,
}

impl SchemaGraph {
    pub fn find_table(&self, schema: &str, table: &str) -> Option<&Table> {
        self.tables
            .iter()
            .find(|t| t.id.schema == schema && t.id.name == table)
    }

    pub fn outbound_fks(&self, schema: &str, table: &str) -> Vec<ForeignKeyEdge> {
        self.foreign_keys
            .iter()
            .filter(|fk| fk.from_table.schema == schema && fk.from_table.name == table)
            .cloned()
            .collect()
    }

    pub fn inbound_fks(&self, schema: &str, table: &str) -> Vec<ForeignKeyEdge> {
        self.foreign_keys
            .iter()
            .filter(|fk| fk.to_table.schema == schema && fk.to_table.name == table)
            .cloned()
            .collect()
    }

    pub fn table_view(&self, schema: &str, table: &str) -> Option<TableView> {
        let table = self.find_table(schema, table)?.clone();
        Some(TableView {
            outbound_fks: self.outbound_fks(schema, table.id.name.as_str()),
            inbound_fks: self.inbound_fks(schema, table.id.name.as_str()),
            table,
        })
    }

    pub fn fk_column_targets(&self, schema: &str, table: &str) -> HashMap<String, Vec<TableRef>> {
        let mut targets: HashMap<String, Vec<TableRef>> = HashMap::new();
        for fk in self
            .foreign_keys
            .iter()
            .filter(|fk| fk.from_table.schema == schema && fk.from_table.name == table)
        {
            for col in &fk.from_columns {
                targets
                    .entry(col.clone())
                    .or_default()
                    .push(fk.to_table.clone());
            }
        }
        targets
    }

    pub fn join_paths(&self, from: &TableRef, to: &TableRef) -> Option<Vec<Vec<TableRef>>> {
        self.find_table(&from.schema, &from.name)?;
        self.find_table(&to.schema, &to.name)?;

        if from == to {
            return Some(vec![vec![from.clone()]]);
        }

        let adjacency = self.join_adjacency();

        let mut queue: VecDeque<TableRef> = VecDeque::new();
        let mut distances: HashMap<TableRef, usize> = HashMap::new();

        queue.push_back(from.clone());
        distances.insert(from.clone(), 0);

        while let Some(current) = queue.pop_front() {
            let current_distance = distances.get(&current).copied().unwrap_or(0);
            let neighbors = adjacency.get(&current).cloned().unwrap_or_default();

            for neighbor in neighbors {
                if distances.contains_key(&neighbor) {
                    continue;
                }
                distances.insert(neighbor.clone(), current_distance + 1);
                queue.push_back(neighbor);
            }
        }

        let Some(target_distance) = distances.get(to).copied() else {
            return None;
        };

        let mut shortest_paths = Vec::new();
        let mut current_path = vec![from.clone()];
        let mut seen_in_path: HashSet<TableRef> = HashSet::new();
        seen_in_path.insert(from.clone());

        collect_shortest_paths(
            from,
            to,
            target_distance,
            &adjacency,
            &distances,
            &mut seen_in_path,
            &mut current_path,
            &mut shortest_paths,
        );

        shortest_paths.sort_by(|a, b| path_sort_key(a, b, from, to));

        Some(shortest_paths)
    }

    fn join_adjacency(&self) -> HashMap<TableRef, Vec<TableRef>> {
        let mut adjacency_sets: HashMap<TableRef, BTreeSet<TableRef>> = HashMap::new();
        for fk in &self.foreign_keys {
            adjacency_sets
                .entry(fk.from_table.clone())
                .or_default()
                .insert(fk.to_table.clone());
            adjacency_sets
                .entry(fk.to_table.clone())
                .or_default()
                .insert(fk.from_table.clone());
        }

        adjacency_sets
            .into_iter()
            .map(|(k, v)| (k, v.into_iter().collect()))
            .collect()
    }
}

fn collect_shortest_paths(
    current: &TableRef,
    target: &TableRef,
    target_distance: usize,
    adjacency: &HashMap<TableRef, Vec<TableRef>>,
    distances: &HashMap<TableRef, usize>,
    seen_in_path: &mut HashSet<TableRef>,
    current_path: &mut Vec<TableRef>,
    shortest_paths: &mut Vec<Vec<TableRef>>,
) {
    if current == target {
        shortest_paths.push(current_path.clone());
        return;
    }

    let current_distance = distances.get(current).copied().unwrap_or(0);
    if current_distance >= target_distance {
        return;
    }

    let neighbors = adjacency.get(current).cloned().unwrap_or_default();
    for neighbor in neighbors {
        let Some(neighbor_distance) = distances.get(&neighbor).copied() else {
            continue;
        };

        if neighbor_distance != current_distance + 1 {
            continue;
        }

        if !seen_in_path.insert(neighbor.clone()) {
            continue;
        }

        current_path.push(neighbor.clone());
        collect_shortest_paths(
            &neighbor,
            target,
            target_distance,
            adjacency,
            distances,
            seen_in_path,
            current_path,
            shortest_paths,
        );
        current_path.pop();
        seen_in_path.remove(&neighbor);
    }
}

fn path_sort_key(
    a: &Vec<TableRef>,
    b: &Vec<TableRef>,
    from: &TableRef,
    to: &TableRef,
) -> std::cmp::Ordering {
    let from_tokens = table_name_tokens(&from.name);
    let to_tokens = table_name_tokens(&to.name);
    let a_score = path_similarity_score(a, &from_tokens, &to_tokens);
    let b_score = path_similarity_score(b, &from_tokens, &to_tokens);

    a.len()
        .cmp(&b.len())
        .then_with(|| b_score.cmp(&a_score))
        .then_with(|| {
            let a_names: Vec<(&str, &str)> = a
                .iter()
                .map(|t| (t.schema.as_str(), t.name.as_str()))
                .collect();
            let b_names: Vec<(&str, &str)> = b
                .iter()
                .map(|t| (t.schema.as_str(), t.name.as_str()))
                .collect();
            a_names.cmp(&b_names)
        })
}

fn path_similarity_score(
    path: &[TableRef],
    from_tokens: &HashSet<String>,
    to_tokens: &HashSet<String>,
) -> i32 {
    if path.len() <= 2 {
        return 0;
    }

    let mut score = 0;
    for table in path.iter().skip(1).take(path.len().saturating_sub(2)) {
        let tokens = table_name_tokens(&table.name);
        let from_overlap = token_overlap(&tokens, from_tokens) as i32;
        let to_overlap = token_overlap(&tokens, to_tokens) as i32;

        score += from_overlap + to_overlap;
        if from_overlap > 0 && to_overlap > 0 {
            score += 10;
        }
    }

    score
}

fn token_overlap(a: &HashSet<String>, b: &HashSet<String>) -> usize {
    a.iter().filter(|token| b.contains(*token)).count()
}

fn table_name_tokens(name: &str) -> HashSet<String> {
    name.split('_')
        .flat_map(|part| part.split(|c: char| !c.is_ascii_alphanumeric()))
        .filter_map(normalize_token)
        .collect()
}

fn normalize_token(token: &str) -> Option<String> {
    let mut t = token.to_ascii_lowercase();
    if t.is_empty() {
        return None;
    }

    if t.len() > 3 && t.ends_with('s') {
        t.pop();
    }

    if t.is_empty() {
        None
    } else {
        Some(t)
    }
}

#[cfg(test)]
mod tests {
    use super::{ForeignKeyEdge, SchemaGraph, Table, TableRef};

    fn table(name: &str) -> Table {
        Table {
            id: TableRef::new("public", name),
            columns: vec![],
        }
    }

    fn fk(from: &str, to: &str, name: &str) -> ForeignKeyEdge {
        ForeignKeyEdge {
            constraint_name: name.to_string(),
            from_table: TableRef::new("public", from),
            from_columns: vec!["id".to_string()],
            to_table: TableRef::new("public", to),
            to_columns: vec!["id".to_string()],
            on_delete: "NO ACTION".to_string(),
            on_update: "NO ACTION".to_string(),
        }
    }

    #[test]
    fn join_path_finds_direct_connection() {
        let graph = SchemaGraph {
            tables: vec![table("users"), table("organizations")],
            foreign_keys: vec![fk("users", "organizations", "users_org_id_fkey")],
        };

        let paths = graph
            .join_paths(
                &TableRef::new("public", "users"),
                &TableRef::new("public", "organizations"),
            )
            .unwrap();

        assert_eq!(paths.len(), 1);
        let path = &paths[0];
        assert_eq!(path.len(), 2);
        assert_eq!(path[0], TableRef::new("public", "users"));
        assert_eq!(path[1], TableRef::new("public", "organizations"));
    }

    #[test]
    fn join_path_finds_multi_hop_connection() {
        let graph = SchemaGraph {
            tables: vec![
                table("users"),
                table("user_organizations"),
                table("organizations"),
            ],
            foreign_keys: vec![
                fk("user_organizations", "users", "uo_user_id_fkey"),
                fk("user_organizations", "organizations", "uo_org_id_fkey"),
            ],
        };

        let paths = graph
            .join_paths(
                &TableRef::new("public", "users"),
                &TableRef::new("public", "organizations"),
            )
            .unwrap();
        let path = &paths[0];

        assert_eq!(
            *path,
            vec![
                TableRef::new("public", "users"),
                TableRef::new("public", "user_organizations"),
                TableRef::new("public", "organizations"),
            ]
        );
    }

    #[test]
    fn join_path_returns_none_when_disconnected() {
        let graph = SchemaGraph {
            tables: vec![table("users"), table("organizations")],
            foreign_keys: vec![],
        };

        let path = graph.join_paths(
            &TableRef::new("public", "users"),
            &TableRef::new("public", "organizations"),
        );

        assert!(path.is_none());
    }

    #[test]
    fn join_path_returns_self_for_same_table() {
        let graph = SchemaGraph {
            tables: vec![table("users")],
            foreign_keys: vec![],
        };

        let path = graph
            .join_paths(
                &TableRef::new("public", "users"),
                &TableRef::new("public", "users"),
            )
            .unwrap();

        assert_eq!(path, vec![vec![TableRef::new("public", "users")]]);
    }

    #[test]
    fn join_paths_returns_all_shortest_options() {
        let graph = SchemaGraph {
            tables: vec![
                table("organizations"),
                table("customers"),
                table("products"),
                table("user_organizations"),
                table("users"),
            ],
            foreign_keys: vec![
                fk("customers", "organizations", "customers_org_id_fkey"),
                fk("customers", "users", "customers_created_by_user_id_fkey"),
                fk("products", "organizations", "products_org_id_fkey"),
                fk("products", "users", "products_created_by_user_id_fkey"),
                fk("user_organizations", "organizations", "uo_org_id_fkey"),
                fk("user_organizations", "users", "uo_user_id_fkey"),
            ],
        };

        let paths = graph
            .join_paths(
                &TableRef::new("public", "organizations"),
                &TableRef::new("public", "users"),
            )
            .unwrap();

        assert_eq!(paths.len(), 3);
        assert_eq!(
            paths,
            vec![
                vec![
                    TableRef::new("public", "organizations"),
                    TableRef::new("public", "user_organizations"),
                    TableRef::new("public", "users"),
                ],
                vec![
                    TableRef::new("public", "organizations"),
                    TableRef::new("public", "customers"),
                    TableRef::new("public", "users"),
                ],
                vec![
                    TableRef::new("public", "organizations"),
                    TableRef::new("public", "products"),
                    TableRef::new("public", "users"),
                ],
            ]
        );
    }
}
