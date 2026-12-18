import type { ComponentType } from "react";
import BoardPage from "./Board";
import WorkflowsPage from "./Workflows";
import TriggersPage from "./Triggers";
import AccountsPage from "./Accounts";
import UsagePage from "./Usage";
import ToolsPage from "./Tools";
import OrgsPage from "./Orgs";
import AgentsPage from "./Agents";
import TeamPage from "./Team";
import GoalsPage from "./Goals";

// The pages built from the design source's kit, each in its own file, by the address that opens it. The Shell draws
// the one the address names; the left column links to them. (One file is served, ui.js, so they are not split off.)
export const KIT_PAGES: Record<string, ComponentType> = {
  board: BoardPage, workflows: WorkflowsPage, triggers: TriggersPage,
  accounts: AccountsPage, usage: UsagePage, tools: ToolsPage, orgs: OrgsPage, agents: AgentsPage, team: TeamPage, goals: GoalsPage,
};
