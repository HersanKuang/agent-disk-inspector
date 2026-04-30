export default {
  "*.{ts,tsx,js,jsx,mjs,cjs}": [
    "oxlint --fix",
    "oxfmt --write",
    "cspell --no-progress --no-must-find-files",
  ],
  "*.{json,jsonc,css,md,yml,yaml}": [
    "oxfmt --write",
    "cspell --no-progress --no-must-find-files",
  ],
  "*.{rs,toml}": "cspell --no-progress --no-must-find-files",
};
