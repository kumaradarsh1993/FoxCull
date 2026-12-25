// This repo is public. Look for the usual slips in every tracked text file: an email address
// that isn't GitHub's or Anthropic's private one, a home folder, a phone number, a key.
// Names of people can't be listed here without publishing them, so those need a reader: a file
// `.private-words` beside this repo's .git (never committed) may hold one word per line.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";

const files = execFileSync("git", ["ls-files", "-z"], { encoding: "utf8" })
  .split("\0")
  .filter((f) => f && !/(^|\/)(package-lock\.json|Cargo\.lock)$|\.(png|jpe?g|ico|icns|webp|gif)$/i.test(f));
const rules = [
  ["email address", /[\w.+-]+@(?!users\.noreply\.github\.com|noreply\.github\.com|anthropic\.com|example\.)[a-z0-9-]+(\.[a-z0-9-]+)*\.(com|in|org|net|io|edu|local)\b/i],
  ["home folder", /[A-Z]:[\\/]Users[\\/](?!Public|you|me|name|demo|alex|<|%|\.\.\.|…)[A-Za-z0-9_-]+|\/(Users|home)\/(?!you|me|name|demo|alex|runner|user|<|\.\.\.|…)[a-z0-9_-]+\//],
  ["phone number", /(?<![\d.])(\+91[ -]?)?[6-9]\d{9}(?![\d.])/],
  ["key", /gh[pousr]_[A-Za-z0-9]{20,}|AKIA[A-Z0-9]{16}|sk-[A-Za-z0-9-]{20,}|BEGIN [A-Z ]*PRIVATE KEY/],
];
if (existsSync(".private-words")) {
  const words = readFileSync(".private-words", "utf8").split(/\r?\n/).filter(Boolean);
  if (words.length) rules.push(["private word", new RegExp(`\\b(${words.join("|")})\\b`, "i")]);
}
let bad = 0;
for (const f of files) {
  if (f === "scripts/check-private.mjs") continue;
  readFileSync(f, "utf8")
    .split("\n")
    .forEach((line, i) => {
      for (const [what, re] of rules) {
        const m = re.exec(line);
        if (m) {
          bad++;
          console.log(`${f}:${i + 1}: ${what}: ${m[0]}`);
        }
      }
    });
}
console.log(bad ? `${bad} to look at` : "ok: nothing private found");
process.exit(bad ? 1 : 0);
