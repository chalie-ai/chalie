---
name: create-skill
description: How to write a new Agent Skill that saves a workflow so it can be repeated, and how to test it. Use when the user asks to create, save or update a skill.
metadata:
  keywords: skill, skills
---

# Create a skill

A skill saves a workflow so it can be followed again later. Write one only when the user asks for it.

## 1. Agree on the workflow

- Write down the steps the user described, or the steps you just took for them. Ask about anything unclear before writing.
- One skill covers one task. If the workflow is really two tasks, make two skills.
- If a skill for this task already exists, read it with the `$SkillAbility` tool and update it instead of making a new one.

## 2. Pick the name

- Lowercase letters, digits and hyphens only, at most 64 characters, with no leading, trailing or double hyphens: `weekly-report`, `car-repair`.
- The folder name must be exactly the name.

## 3. Write SKILL.md

Create `$skills_folder/<name>/SKILL.md`.

```markdown
---
name: weekly-report
description: Builds the weekly sales report from the shared spreadsheet and emails it to the team. Use when the user asks for the weekly report or a sales summary.
metadata:
  keywords: weekly-report, sales, spreadsheet, revenue
---

# Weekly report

1. ...
```

- `description`: 1 to 1024 characters. Say what the skill does and when to use it.
- `metadata.keywords`: up to 8, comma-separated, each one word or words joined by hyphens: `car-repair`, never `car repair`. Pick words the user would say when they need this skill. If you leave them out, keywords are generated for you.
- The body: the steps in order, written as instructions to yourself. Include the exact commands, paths, names and formats, and how to tell that each step worked. Leave out what any capable assistant already knows. Keep it under 500 lines.

## 4. Optional files

- `scripts/`: code the steps run. A script must run without waiting for input (take everything as arguments) and print a clear error when it fails.
- `references/`: longer documents, read only when a step says so.
- `assets/`: templates and other files the steps use.

Refer to them by their path inside the skill folder, for example `scripts/build.py`.

## 5. Test it

1. Read it back with the `$SkillAbility` tool by its name. If no skill has that name, the folder or the name is wrong.
2. Run every script once with realistic arguments and fix what fails.
3. Follow the steps on the user's real example, or a small one, using only what the skill says. Anything you had to work out that the skill does not say is missing: add it.
4. Tell the user the skill's name, the keywords that bring it up, and that typing `/<name>` in a message uses it.
