# The record's actions

The record (`HOME/record/ledger.ndjson`) holds one entry per step: who acted (`actor`), what happened (`action`), what
it is about (`subject`) and the step's own facts (`detail`). How the record is kept and checked is in
[architecture.md](architecture.md); this page lists every `action` it can hold.

The list is one table in the program, `crates/workroom/src/record_actions.rs`. The page reads it from
`GET /api/record/actions` (`{"actions": [{"name", "words", "fields", "writer"}]}`) and says each entry as a sentence
after who did it: "You", "Workroom", or the agent. `{field}` in the words stands for that field of the entry's detail.
For some actions the page says more than these words (whether a check passed, how a request was answered); every
other action is said with the words here, so no entry is shown as its bare name.

`cargo test` holds the table to the program: every action the program writes is in it, every action in it is written
(by Workroom, or by the record itself), unless it is kept to read the entries of earlier versions, and this page
prints it as it is. Another document that names an action names one of these.

<!-- actions: start -->
| Action | In words | Written by |
| --- | --- | --- |
| `workroom.start` | Workroom started | Workroom |
| `workroom.restart` | restarted Workroom | Workroom |
| `workroom.recover` | picked up after a restart | Workroom |
| `workroom.backup` | made the backup {name} | Workroom |
| `workroom.tidy` | tidied up after finished tasks | Workroom |
| `record.repair` | finished the record's last entry after a stop cut it short | the record |
| `page.password_chosen` | chose the page password | Workroom |
| `page.sign_in` | signed in to the page | Workroom |
| `page.sign_out` | signed out of the page | Workroom |
| `consent.accept` | accepted Before you start | Workroom |
| `consent.withdraw` | took back Before you start | Workroom |
| `project.add` | added a project {name} | Workroom |
| `project.clone` | cloned {url} | Workroom |
| `project.new_folder` | made a new folder {path} | Workroom |
| `project.track` | started tracking a folder with git | Workroom |
| `project.base_update` | moved the project's {base} forward to {upstream} ({commits} commits) | Workroom |
| `project.base_merge` | merged {upstream} into the project's {base} ({commits} commits in, {own} of its own kept) | Workroom |
| `project.check_command` | set the check command to {command} | Workroom |
| `project.after_finish` | set the command for after Finish to {command} | Workroom |
| `project.check_prepare` | set the check's prepare step to {prepare} | Workroom |
| `project.check_carry` | set what the check carries in to {carry} | Workroom |
| `project.check_when` | set when the check runs to {when} | Workroom |
| `project.rule_removed` | took back an "always allow" of {tool} in a project | Workroom |
| `project.org` | put a project in the organization {org} | Workroom |
| `project.workflow` | set the workflow of a project's new tasks to {workflow} | Workroom |
| `project.intake` | set the intake word a project carries to {intake} | Workroom |
| `chats.make` | made the project of quick chats | Workroom |
| `chat.carry` | carried the chat into task {task} | Workroom |
| `settings.set` | set {key} to {value} | Workroom |
| `settings.unset` | set {key} back to the default | Workroom |
| `settings.project.set` | set {key} to {value} in a project | Workroom |
| `settings.project.unset` | set {key} in a project back to every project's | Workroom |
| `settings.account.add` | added the account {id} | Workroom |
| `settings.account.change` | changed the account {id} | Workroom |
| `settings.account.remove` | removed the account {id} | Workroom |
| `settings.budget.add` | added the budget {id} | Workroom |
| `settings.budget.change` | changed the budget {id} | Workroom |
| `settings.budget.remove` | removed the budget {id} | Workroom |
| `settings.mcp.add` | added the tool {id} | Workroom |
| `settings.mcp.change` | changed the tool {id} | Workroom |
| `settings.mcp.remove` | removed the tool {id} | Workroom |
| `settings.mcp.grants_dropped` | took out the "always allow" answers of the tool {id}, changed in the settings file | Workroom |
| `account.key.set` | kept a key for the account {account} | Workroom |
| `account.program_run` | ran {command} for the account {account} from the page | Workroom |
| `account.program_run_end` | the {what} run of the account {account} ended (exit code {exit_code}) | Workroom |
| `account.key.remove` | removed the key of the account {account} | Workroom |
| `account.rest` | the account {account} reached its usage limit and rests | Workroom |
| `named_agent.add` | added the agent {name} | Workroom |
| `named_agent.change` | changed the agent {name} | Workroom |
| `named_agent.remove` | removed the agent {id} | Workroom |
| `goal.add` | added the goal {name} | Workroom |
| `goal.change` | changed the goal {name} | Workroom |
| `goal.remove` | removed the goal {id} | Workroom |
| `task.create` | new task: {title} | Workroom |
| `task.goal` | put the task in the goal {goal} | Workroom |
| `link.add` | linked task {from} to task {to} ({kind}) | Workroom |
| `request.make` | asked the goal {name}: {title} | Workroom |
| `request.answer` | the request {request} was answered ({outcome}) | Workroom |
| `link.remove` | took away the link of task {from} to task {to} ({kind}) | Workroom |
| `task.start` | started | Workroom |
| `task.start_failed` | the start failed: {why} | Workroom |
| `task.merge` | finished into {into} | Workroom |
| `task.after_finish_start` | started the command for after Finish: {command} | Workroom |
| `task.after_finish` | the command for after Finish ended: {result} | Workroom |
| `task.push` | pushed {branch} to {remote} | Workroom |
| `task.draft_pr` | opened a draft pull request of {branch} into {into} | Workroom |
| `task.discard` | discarded | Workroom |
| `task.update` | updated from the base | Workroom |
| `task.update_waits` | asked for an update from the base when the turn ends | Workroom |
| `task.base_behind` | saw the project's {base} behind {upstream} (commits behind: {behind}) | Workroom |
| `task.base_fetch_failed` | could not fetch {upstream} to compare the project's {base} with it: {why} | Workroom |
| `task.reopen` | reopened | Workroom |
| `task.release` | let the held task go | Workroom |
| `task.move` | moved the task from step {from} to {to} | Workroom |
| `task.comment` | wrote to the task: {text} | Workroom |
| `task.config` | changed how the task runs | Workroom |
| `task.referred` | sent a message with the summary of task {from_task} | Workroom |
| `task.agent` | put the agent {name} on the task | Workroom |
| `task.account_fallback` | moved the task to the account {to} while {from} rests | Workroom |
| `prompt.send` | prompt: {text} | Workroom |
| `prompt.steer` | sent while it worked: {text} | Workroom |
| `prompt.queue` | queued a message: {text} | Workroom |
| `prompt.queue.edit` | changed a queued message: {text} | Workroom |
| `prompt.queue.move` | moved a queued message | Workroom |
| `prompt.unqueue` | took back a queued message | Workroom |
| `turn.end` | turn ended | Workroom |
| `session.sandbox` | sandbox up | Workroom |
| `session.stop` | stopped | Workroom |
| `session.git_view` | could not lay out the repository's read-only view: {why} | Workroom |
| `session.settings_removed` | removed a settings file the agent wrote: {file} | Workroom |
| `session.network_opened` | opened {places} for the agent's remote tools | Workroom |
| `wall.unsure` | the wall may be weaker: the account's own settings outrank it | Workroom |
| `agent.acp` | started {agent} over the Agent Client Protocol | Workroom |
| `agent.mode_refused` | stopped the turn: the agent changed its own mode to {mode} | Workroom |
| `agent.reply_error` | the agent's reply was an error: {text} | Workroom |
| `agent.no_reply` | the agent ended its turn without a reply | Workroom |
| `agent.kept_ready` | went on in the agent program kept ready since the last turn | Workroom |
| `agent.sign_in_out` | took the agent's sign-in out of the sandbox before the prompt | Workroom |
| `agent.sign_in_left` | could not take the agent's sign-in out of the sandbox | Workroom |
| `agent.sign_in_renewed` | showed the agent a sign-in renewed during its turn | Workroom |
| `agent.tools_not_offered` | did not offer the agent tools it cannot take: {tools} | Workroom |
| `permission.ask` | asks to use {tool} | Workroom |
| `permission.answer` | answered a request to use {tool} | Workroom |
| `permission.rule` | answered by a rule: {what} | Workroom |
| `permission.rule_dropped` | took out an "always allow" of commands that start with {prefix}: it let any code through | Workroom |
| `work.commit` | committed {commit} | Workroom |
| `work.takeback` | brought back {written} files | Workroom |
| `work.left_out` | left build output out of the commit | Workroom |
| `work.read_only` | the turn only read: nothing to bring back | Workroom |
| `work.token_removed` | removed files that held what looks like a sign-in token: {files} | Workroom |
| `work.problem` | problem: {what} | Workroom |
| `check.run` | ran the check on {head} | Workroom |
| `budget.allow` | allowed {turns} more turns past budget {budget} | Workroom |
| `budget.pass` | let a turn past budget {budget}, as allowed | Workroom |
| `budget.warn` | budget {budget} is {percent}% used | Workroom |
| `budget.stop` | stopped the turn: budget {budget} is used up | Workroom |
| `budget.unmeasured` | budget {budget} cannot count this turn: {why} | Workroom |
| `budget.return` | gave back an allowed turn of budget {budget}: the turn did not start | Workroom |
| `message.send` | sent message #{message} | Workroom |
| `message.deliver` | gave message #{message} to the agent | Workroom |
| `message.release` | released held message #{message} | Workroom |
| `message.drop` | dropped message #{message} | Workroom |
| `proposal.make` | proposed a task: {title} | Workroom |
| `proposal.accept` | started proposal #{proposal} as a task | Workroom |
| `proposal.dismiss` | dismissed proposal #{proposal}: {title} | Workroom |
| `room.make` | made the team chat {name} | Workroom |
| `room.say` | wrote to a team chat: {text} | Workroom |
| `room.stop` | stopped the team chat | Workroom |
| `room.turn` | an agent answered in the team chat | Workroom |
| `org.add` | added the organization {org} | Workroom |
| `org.change` | changed the organization {org} | Workroom |
| `org.remove` | removed the organization {org} | Workroom |
| `workflow.add` | added the workflow {id} | Workroom |
| `workflow.change` | changed the workflow {id} | Workroom |
| `workflow.layout` | moved the steps of the workflow {id} on its map | Workroom |
| `workflow.remove` | removed the workflow {id} | Workroom |
| `workflow.action` | ran {action} in step {step}: {result} | Workroom |
| `workflow.flag` | the workflow stopped and waits for you: {why} | Workroom |
| `workflow.interrupted` | a restart cut short what the workflow ran in step {step} | Workroom |
| `workflow.note` | the agent left a note in step {step} | Workroom |
| `workflow.prompt` | told the agent the prompt {path} | Workroom |
| `workflow.stop` | stopped the workflow's command | Workroom |
| `prompt.write` | wrote the prompt {path} | Workroom |
| `prompt.remove` | removed the prompt {path} | Workroom |
| `hook.add` | added the hook {id} | Workroom |
| `hook.change` | changed the hook {id} | Workroom |
| `hook.remove` | removed the hook {id} | Workroom |
| `hook.secret` | made a new key for the hook {id} | Workroom |
| `hook.receive` | took a request of the hook {id} as task {task} | Workroom |
| `hook.refuse` | refused a request of the hook {id}: {why} | Workroom |
| `schedule.fire` | the schedule {schedule} made task {task} | Workroom |
| `schedule.skip` | the schedule {schedule} skipped a time: {why} | Workroom |
| `decision` | decided ({area}): {choice} | the record |
| `project.decision_level` | set how much agents decide alone in {area} | earlier versions |
| `project.decision_proposal_put_off` | put off the proposal for {area} for 4 weeks | earlier versions |
| `project.decision_areas` | set the decision areas of a project | earlier versions |
| `review.start` | review started | earlier versions |
| `review.verdict` | review finished: {verdict} | earlier versions |
| `task.sendback` | sent back to the author | earlier versions |
<!-- actions: end -->
