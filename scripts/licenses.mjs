import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const read = file => readFileSync(file, "utf8").replaceAll("\r\n", "\n").trim();
const json = file => JSON.parse(read(file));
const run = (cmd, ...args) => execFileSync(cmd, args, { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
const target = process.env.CARGO_BUILD_TARGET || run("rustc", "-vV").match(/^host: (\S+)/m)[1];
const cargo = JSON.parse(run("cargo", "metadata", "--format-version", "1", "--locked",
  "--manifest-path", "src-tauri/Cargo.toml", "--filter-platform", target));
const root = cargo.resolve.nodes.find(n => n.id === cargo.resolve.root);
const direct = new Set(root.dependencies);
const packages = [];
const texts = [];
const textIds = new Map();

function document(label, file) {
  const text = read(file);
  if (!textIds.has(text)) {
    textIds.set(text, texts.length);
    texts.push(text);
  }
  return { label, id: textIds.get(text) };
}

function collect(source, dir, pkg, primary) {
  const { name, version } = pkg;
  const license = pkg.license || "未声明";
  const authors = pkg.authors || (pkg.author ? [pkg.author] : pkg.contributors || []);
  const repo = pkg.repository?.url || pkg.repository;
  const url = [pkg.homepage, repo].filter(v => typeof v === "string")
    .map(v => v.replace(/^git\+/, "").replace(/\.git$/, ""))
    .find(v => /^https:\/\//.test(v)) || (source === "npm"
      ? "https://www.npmjs.com/package/" + name : "https://crates.io/crates/" + name);
  const files = readdirSync(dir, { withFileTypes: true }).filter(f => f.isFile()
    && /^(licen[cs]es?|copying|unlicense|copyright|notice)([._-]|$)/i.test(f.name)
    && !/\.(json|js|ts)$/i.test(f.name)).map(f => f.name).sort();
  const docs = files.map(file => document(file, join(dir, file)));
  if (pkg.license_file && !files.includes(pkg.license_file)) {
    docs.push(document(pkg.license_file, join(dir, pkg.license_file)));
  }
  packages.push({ source, name, version, license, url, repo, primary, docs,
    authors: authors.map(a => typeof a === "string" ? a : a.name).filter(Boolean).join("、") });
}

const lock = json("package-lock.json").packages;
const main = { ...lock[""].dependencies, ...lock[""].devDependencies };
for (const [dir, entry] of Object.entries(lock)) {
  if (!dir || !existsSync(join(dir, "package.json"))) continue;
  const pkg = json(join(dir, "package.json"));
  if (pkg.version !== entry.version) throw Error(dir + " 版本与锁文件不符，请先运行 npm ci");
  collect("npm", dir, pkg, dir === "node_modules/" + pkg.name && Object.hasOwn(main, pkg.name));
}
for (const pkg of cargo.packages) {
  if (pkg.id !== root.id) collect("Cargo", dirname(pkg.manifest_path), pkg, direct.has(pkg.id));
}

// Some published packages omit the repository's license file. Use upstream
// copies or clearly labeled SPDX reference texts. Sources for scripts/licenses:
// https://github.com/wravery/webview2-rs/blob/main/LICENSE
// https://github.com/owengage/fastnbt/blob/master/LICENSE
// https://github.com/spdx/license-list-data/tree/main/text
for (const pkg of packages) {
  if (!pkg.docs.some(d => /^(licen|copying|unlicense)/i.test(d.label) && !d.label.endsWith(".spdx"))) {
    const sibling = packages.find(p => p.repo && p.repo === pkg.repo
      && p.license.split(" OR ").sort().join() === pkg.license.split(" OR ").sort().join()
      && p.docs.some(d => /^licen/i.test(d.label) && !d.label.endsWith(".spdx")));
    if (sibling) {
      pkg.docs.push(...sibling.docs.filter(d => /^licen/i.test(d.label) && !d.label.endsWith(".spdx"))
        .map(d => ({ ...d, label: sibling.name + " · " + d.label })));
    } else {
      const upstream = pkg.repo === "https://github.com/wravery/webview2-rs" ? "webview2-rs"
        : pkg.repo === "https://github.com/owengage/fastnbt" ? "fastnbt" : null;
      if (upstream) pkg.docs.push(document(upstream + " · LICENSE", "scripts/licenses/" + upstream + ".txt"));
      for (const id of ["MPL-2.0", "Apache-2.0", "MIT"]) {
        if (pkg.license.includes(id) && !(id === "MIT" && upstream)) {
          pkg.docs.push(document("SPDX 标准文本 · " + id, "scripts/licenses/" + id + ".txt"));
        }
      }
    }
  }
}
packages.sort((a, b) => a.name.localeCompare(b.name, "en"));
writeFileSync("public/third-party.json", JSON.stringify({ packages, texts, target },
  (key, value) => key === "repo" ? undefined : value));
console.log("第三方依赖清单", target, packages.length);
