---
name: recipe-guide
description: Answers a recipe request with a step-by-step artifact page that has photos and a how-to video. Use when the user asks for a recipe, or how to cook or bake a dish.
metadata:
  keywords: recipe, recipes, cook, cooking, bake, baking, make, ingredients
---

# Recipe guide

A recipe is answered with an artifact page, not a chat reply. The `$ArtifactAgentAbility` tool builds the page and sees only its brief, so gather everything first.

## 1. Gather

- **The recipe:** title, a one-line intro, servings, prep and cook time, ingredients with quantities, and numbered steps. Follow what the user asked for (servings, diet, equipment). If they name a specific recipe, look it up with `$SearchAbility` with category `web`.
- **Photos:** use `$SearchAbility` with category `images` to find a photo of the finished dish, and of up to 3 steps where seeing the result helps ("dough after kneading"). Use the image addresses it returns.
- **Video:** use `$SearchAbility` with category `videos` to find a YouTube video for "<dish> recipe" and take the first one and its title. Its video id is the `v=` value. If no YouTube result turns up, leave the video out.

## 2. Brief the artifact

Call `$ArtifactAgentAbility` with the name `<dish>-recipe` and a prompt that:

- starts with "Follow the `artifact` skill.";
- writes out the whole recipe and every image and video URL;
- asks for this page, top to bottom:
  1. The title, the dish photo at full width, then servings and times.
  2. Ingredients as a checklist the cook can tick off.
  3. Steps as numbered cards, each with its photo when it has one.
  4. If there is a video, its title, then the video in a 16:9 `<iframe src="https://www.youtube-nocookie.com/embed/<id>" allowfullscreen>`, with the YouTube link under it.
- asks for every `<img>` to have alt text, `referrerpolicy="no-referrer"` and `onerror="this.remove()"`, so a dead link leaves no broken image.

## 3. Reply

In one or two lines, name the dish and say the page has the full recipe. Do not repeat the recipe in chat.
