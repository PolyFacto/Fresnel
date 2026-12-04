# Agent convention

This document describes how Claude uses subagents to shorten the time a task takes: when to run several of them in parallel, when not to, how to brief them and what stays with the main conversation. How a task goes from an issue to a merged pull request is described in [`task.md`](../procedures/task.md).

## When to parallelise

Run subagents in parallel when a task splits into parts that do not depend on each other, for example:

- several files or documents to write or update, each on its own;
- research that sweeps many files or sources, where only the conclusion matters;
- a review of the pull request that is not anchored on the reasoning that produced it (see [`pull_request.md`](pull_request.md)).

Launch the subagents of independent parts in a single message, so that they run at the same time.

## When not to

Do the work in the main conversation when:

- the task is small: a few tool calls cost less than briefing an agent and reading its report;
- each step needs the result of the previous one;
- the parts edit the same file.

When in doubt, do not spawn an agent.

## Briefing an agent

A subagent knows only what its brief tells it. Every brief gives:

- the goal, and the issue it belongs to;
- the scope: the files it may create or change, and what is out of scope;
- the conventions and documents to follow, as links;
- what was already tried or ruled out;
- what its report must contain.

## One file, one agent

Two subagents never work on the same file at the same time. Split the work so that each file has a single owner.

## What stays with the main conversation

Subagents produce the work. The main conversation alone:

- checks their work before using it;
- commits, following [`commit.md`](commit.md);
- pushes and opens the pull request, following [`pull_request.md`](pull_request.md);
- talks with the user, and follows the "Who decides" rules of [`task.md`](../procedures/task.md).

A subagent that finds something outside its brief, such as a bug, an idea or an open design question, reports it instead of handling it.
