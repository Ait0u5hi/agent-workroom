//! The tables of the file named by an id: accounts, budgets, hooks and tools (MCP servers).

use super::*;

impl Settings {
    /// The ids of the accounts in the file, in the file's order.
    pub fn account_ids(&self) -> Vec<String> {
        self.doc
            .get(ACCOUNTS)
            .and_then(Item::as_table_like)
            .map(|t| t.iter().map(|(k, _)| k.to_string()).collect())
            .unwrap_or_default()
    }

    /// An account's table, as written.
    pub fn account_text(&self, id: &str) -> Option<AccountText> {
        let table = self
            .doc
            .get(ACCOUNTS)?
            .as_table_like()?
            .get(id)?
            .as_table_like()?;
        let s = |key: &str| {
            table
                .get(key)
                .and_then(Item::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        };
        Some(AccountText {
            kind: s("kind"),
            label: s("label"),
            login_dir: s("login_dir"),
            program: s("program"),
            base_url: s("base_url"),
            model: s("model"),
            api: s("api"),
            key_header: s("key_header"),
            context_tokens: match table.get(CONTEXT_TOKENS).and_then(Item::as_integer) {
                Some(n) => n.to_string(),
                None => s(CONTEXT_TOKENS),
            },
            args: s("args"),
            egress: s("egress"),
            login_file: s("login_file"),
        })
    }

    /// Write an account's table, or take it out. Values that are empty are left out; the last account takes the
    /// table of accounts with it.
    pub(crate) fn put_account(&mut self, id: &str, new: Option<&AccountText>) {
        let root = self.doc.as_table_mut();
        if new.is_some() && !root.contains_key(ACCOUNTS) {
            let mut t = Table::new();
            t.set_implicit(true);
            root.insert(ACCOUNTS, Item::Table(t));
        }
        let Some(accounts) = root.get_mut(ACCOUNTS).and_then(Item::as_table_like_mut) else {
            return;
        };
        match new {
            Some(text) => {
                if !accounts.contains_key(id) {
                    accounts.insert(id, Item::Table(Table::new()));
                }
                if let Some(table) = accounts.get_mut(id).and_then(Item::as_table_like_mut) {
                    for (key, v) in text.pairs() {
                        // The context size is written as a number when it is one; what is not is refused when
                        // the accounts are checked, before the file is saved.
                        let number = (key == CONTEXT_TOKENS)
                            .then(|| v.parse::<i64>().ok())
                            .flatten();
                        if v.is_empty() {
                            table.remove(key);
                        } else if let Some(n) = number {
                            table.insert(key, value(n));
                        } else {
                            table.insert(key, value(v));
                        }
                    }
                }
            }
            None => {
                accounts.remove(id);
            }
        }
        if accounts.is_empty() {
            root.remove(ACCOUNTS);
        }
    }

    /// The ids of the budgets in the file, in the file's order.
    pub fn budget_ids(&self) -> Vec<String> {
        self.doc
            .get(BUDGETS)
            .and_then(Item::as_table_like)
            .map(|t| t.iter().map(|(k, _)| k.to_string()).collect())
            .unwrap_or_default()
    }

    /// A budget's table, as written.
    pub fn budget_text(&self, id: &str) -> Option<BudgetText> {
        self.doc
            .get(BUDGETS)?
            .as_table_like()?
            .get(id)?
            .as_table_like()
            .map(budget_text_of)
    }

    /// Every budget of the file, read and checked.
    pub fn budgets(&self) -> Result<Vec<Budget>, String> {
        self.budget_ids()
            .iter()
            .map(|id| {
                Budget::parse(id, &self.budget_text(id).unwrap_or_default())
                    .map_err(|why| format!("[{BUDGETS}.{id}]: {why}"))
            })
            .collect()
    }

    /// Write a budget's table, or take it out. Values that are empty are left out, numbers are written as
    /// numbers, and the last budget takes the table of budgets with it.
    pub(crate) fn put_budget(&mut self, id: &str, new: Option<&BudgetText>) {
        let root = self.doc.as_table_mut();
        if new.is_some() && !root.contains_key(BUDGETS) {
            let mut t = Table::new();
            t.set_implicit(true);
            root.insert(BUDGETS, Item::Table(t));
        }
        let Some(budgets) = root.get_mut(BUDGETS).and_then(Item::as_table_like_mut) else {
            return;
        };
        match new {
            Some(text) => {
                if !budgets.contains_key(id) {
                    budgets.insert(id, Item::Table(Table::new()));
                }
                if let Some(table) = budgets.get_mut(id).and_then(Item::as_table_like_mut) {
                    for (key, v) in text.pairs() {
                        let number = ["limit", "warn_at"].contains(&key);
                        match (v.is_empty(), number, v.parse::<i64>(), v.parse::<f64>()) {
                            (true, ..) => {
                                table.remove(key);
                            }
                            (false, true, Ok(n), _) => {
                                table.insert(key, value(n));
                            }
                            (false, true, _, Ok(n)) => {
                                table.insert(key, value(n));
                            }
                            _ => {
                                table.insert(key, value(v));
                            }
                        }
                    }
                }
            }
            None => {
                budgets.remove(id);
            }
        }
        if budgets.is_empty() {
            root.remove(BUDGETS);
        }
    }

    /// The ids of the hooks in the file, in the file's order.
    pub fn hook_ids(&self) -> Vec<String> {
        self.doc
            .get(HOOKS)
            .and_then(Item::as_table_like)
            .map(|t| t.iter().map(|(k, _)| k.to_string()).collect())
            .unwrap_or_default()
    }

    /// A hook's table, as written.
    pub fn hook_text(&self, id: &str) -> Option<HookText> {
        let table = self
            .doc
            .get(HOOKS)?
            .as_table_like()?
            .get(id)?
            .as_table_like()?;
        let s = |key: &str| {
            table
                .get(key)
                .and_then(Item::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        };
        Some(HookText {
            project: s("project"),
            workflow: s("workflow"),
            org: s("org"),
            title: s("title"),
        })
    }

    /// Every hook of the file, by its id.
    pub fn hooks(&self) -> BTreeMap<String, HookText> {
        self.hook_ids()
            .into_iter()
            .filter_map(|id| Some((id.clone(), self.hook_text(&id)?)))
            .collect()
    }

    /// Write a hook's table, or take it out. Values that are empty are left out; the last hook takes the table of
    /// hooks with it.
    pub(crate) fn put_hook(&mut self, id: &str, new: Option<&HookText>) {
        let root = self.doc.as_table_mut();
        if new.is_some() && !root.contains_key(HOOKS) {
            let mut t = Table::new();
            t.set_implicit(true);
            root.insert(HOOKS, Item::Table(t));
        }
        let Some(hooks) = root.get_mut(HOOKS).and_then(Item::as_table_like_mut) else {
            return;
        };
        match new {
            Some(text) => {
                if !hooks.contains_key(id) {
                    hooks.insert(id, Item::Table(Table::new()));
                }
                if let Some(table) = hooks.get_mut(id).and_then(Item::as_table_like_mut) {
                    for (key, v) in text.pairs() {
                        if v.is_empty() {
                            table.remove(key);
                        } else {
                            table.insert(key, value(v));
                        }
                    }
                }
            }
            None => {
                hooks.remove(id);
            }
        }
        if hooks.is_empty() {
            root.remove(HOOKS);
        }
    }

    /// The ids of the tools (MCP servers) in the file, in the file's order.
    pub fn mcp_ids(&self) -> Vec<String> {
        self.doc
            .get(MCP)
            .and_then(Item::as_table_like)
            .map(|t| t.iter().map(|(k, _)| k.to_string()).collect())
            .unwrap_or_default()
    }

    /// A tool's table, as written.
    pub fn mcp_text(&self, id: &str) -> Option<McpText> {
        let table = self
            .doc
            .get(MCP)?
            .as_table_like()?
            .get(id)?
            .as_table_like()?;
        let s = |key: &str| {
            table
                .get(key)
                .and_then(Item::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        };
        Some(McpText {
            command: s("command"),
            url: s("url"),
            args: table
                .get("args")
                .and_then(Item::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            env: table
                .get("env")
                .and_then(Item::as_table_like)
                .map(|t| {
                    t.iter()
                        .filter_map(|(k, v)| Some((k.to_string(), v.as_str()?.to_string())))
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

    /// Write a tool's table, or take it out. What is empty is left out; the last tool takes the table of tools
    /// with it.
    pub(crate) fn put_mcp(&mut self, id: &str, new: Option<&McpText>) {
        let root = self.doc.as_table_mut();
        if new.is_some() && !root.contains_key(MCP) {
            let mut t = Table::new();
            t.set_implicit(true);
            root.insert(MCP, Item::Table(t));
        }
        let Some(tools) = root.get_mut(MCP).and_then(Item::as_table_like_mut) else {
            return;
        };
        match new {
            Some(text) => {
                if !tools.contains_key(id) {
                    tools.insert(id, Item::Table(Table::new()));
                }
                if let Some(table) = tools.get_mut(id).and_then(Item::as_table_like_mut) {
                    for (key, v) in [("command", &text.command), ("url", &text.url)] {
                        if v.is_empty() {
                            table.remove(key);
                        } else {
                            table.insert(key, value(v.as_str()));
                        }
                    }
                    if text.args.is_empty() {
                        table.remove("args");
                    } else {
                        let args: Array = text.args.iter().map(String::as_str).collect();
                        table.insert("args", value(args));
                    }
                    if text.env.is_empty() {
                        table.remove("env");
                    } else {
                        let mut env = InlineTable::new();
                        for (name, v) in &text.env {
                            env.insert(name, v.as_str().into());
                        }
                        table.insert("env", value(env));
                    }
                }
            }
            None => {
                tools.remove(id);
            }
        }
        if tools.is_empty() {
            root.remove(MCP);
        }
    }
}
