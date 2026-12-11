---
type: task
id: TL-4
title: Fix failed payments retried twice
task_status: review
task_area: API
assignees: ["@review-bot", "@marek"]
priority: critical
tags: [payments, bug]
due: 2026-12-12
rank: "i"
created: 2026-12-09
---

## Description

A timeout during capture triggers a second charge.

## Notes

- 2026-12-10 @coder-bot: idempotency key added, tests pass.
- 2026-12-11 @review-bot: reviewing the retry path.
