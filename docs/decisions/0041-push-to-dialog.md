# ADR 0041: Push to… dialog

- Status: Accepted
- Date: 2026-12-17

## Context

Push sends the checked-out branch to one computed destination: its upstream,
or a branch of the same name on the push remote. Users could not push to
another remote branch, or create one with a different name.

## Decision

- **Push stays one click.** An arrow beside it, and **Push to…** in the
  Repository menu, open a dialog with the remote and the remote branch,
  proposing the destination plain Push would use.
- **Application.** The `PreparePush` query reads the default destination and
  the upstream from one `push_config` call. `Push::execute_to` pushes to a
  given destination; `Push::execute` computes the default and uses it.
- **The branch is pushed by name.** `RemoteSync::push` takes the local branch
  and sends `refs/heads/<branch>:refs/heads/<destination>` instead of `HEAD`.
  A Retry or Force push clicked after switching branches would otherwise
  send the wrong commits.
- **Creating asks first.** A name the remote does not have (as of the last
  fetch) is created only after a question naming it. The question is a second
  dialog above the form rather than the shared `ConfirmDialog`, whose cancel
  closes every operation dialog and would lose what was typed.
- **Tracking is a choice.** The checkbox starts checked only for a branch that
  tracks nothing, so a one-off push does not redirect later pushes and pulls.
- **No force push in the form.** It is offered after a rejection, for the same
  destination. Pull is offered only when the destination is the upstream,
  because it would bring in a different branch otherwise.
- **Profiles.** Confirmation (ADR 0038) is asked for when the profile of the
  local branch or of the chosen remote branch's name requires it.
- **GUI state.** `PushToForm` (a presenter) holds the form as plain values;
  `PushToBridge` carries its view to Slint.

## Alternatives considered

- Opening the dialog on every push: an extra step for the common case.
- An editable combo box with a popup: the list is inline instead, so the focus
  stays in the field and no popup has to make way for the code editor.

## Consequences

- Remote branches are known as of the last fetch. If a branch described as new
  already exists, git fast-forwards it or rejects the push; nothing is
  overwritten.
- Pushing while `HEAD` is detached is still not offered.
