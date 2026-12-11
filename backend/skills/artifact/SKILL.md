---
name: artifact
description: How to brief and build a Chalie artifact, a single HTML page shared with the user, so it reads well on a phone and works inside Chalie's viewer. Use when the user asks for an artifact, a page, a dashboard, a chart, a tracker or anything to look at or share.
metadata:
  keywords: artifact, artifacts, dashboard, webpage
---

# Artifacts

An artifact is one self-contained HTML file. It is built by the artifact subagent through the `artifact` tool, opened in Chalie's viewer, and shared with the user as a link.

## 1. Writing the brief (the agent calling the `artifact` tool)

The subagent sees only your prompt. Put everything it needs in it:

- Start the prompt with "Follow the `artifact` skill."
- What the page is for and who reads it. Most people open it on a phone.
- All the content, data and numbers, written out in full. Never "the data above": the subagent cannot see this conversation.
- For an edit: name the existing artifact and describe only what changes.

## 2. Where the page runs

Chalie shows artifacts in a sandboxed frame that allows scripts and nothing else. In that frame:

- `localStorage`, `sessionStorage` and IndexedDB throw. Keep state in variables.
- `alert`, `confirm` and `prompt` do nothing. Build any dialog into the page.
- Forms cannot submit. Handle the submit event in script with `preventDefault()`.
- Popups and `target="_blank"` links are blocked, and downloads are blocked. Show a URL as text, and offer a Copy button instead of a download.
- Libraries load from public CDNs. Pin an exact version, and use one only when it does real work.

The file starts from Chalie's template, which loads Bootstrap 5 and Open Sans. Build on it; do not remove it.

## 3. Content first

- What they asked for is the page. A tool, list, form or game sits at the top under a short title, already working, with no intro before it.
- Data and reports lead with the finding as the title, then the key figures, then the main chart.
- Use only the numbers you were given. Never invent figures, quotes or results. If sample content is needed, write it in full and say once, in one small line, that it is sample.
- Every fact appears once and is visible without clicking. Only long reference tables may fold into `<details>`.

## 4. Built for a phone

- No sideways scrolling at 360px. Wrap every table and code block in a `div` with `overflow-x: auto`.
- Buttons and other tap targets at least 44px tall; inputs at 16px, so phones do not zoom in.
- Body text 16px. Nothing smaller than 13px.
- Support light and dark themes through `prefers-color-scheme`, with an explicit page background.

## 5. Charts

- Simple bars and progress meters are HTML rows with a percentage width.
- Draw SVG charts at the box's real size, and redraw on resize with a `ResizeObserver`.
- The chart's title states what it shows. Label values and series directly, so no legend is needed.

## 6. Code that does not break

- Put the script last in `<body>`, wrapped in `{ }`. One error blanks every chart.
- Insert data as text (`textContent`), never as HTML.
- Use the local date for "today", never `toISOString()`.

## 7. Before you finish

Read the file back once. Check that every item from the brief is on the page, that no number was made up, and that nothing is wider than a phone screen.
