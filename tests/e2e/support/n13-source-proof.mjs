/**
 * N13 후보 소스 증명 공용기.
 *
 * 결론: 후보 입력은 실행 시 고정한 commit/index tree와 파일별로 대조한다.
 * 현재 worktree를 복사한 뒤 HEAD 문자열만 맞추거나, 64자리 diff 모양만 검사하는
 * 방식은 다른 바이트를 같은 후보로 오인하므로 기각했다. `.env*`와 빌드/의존성
 * 디렉터리와 Next가 build 중 만드는 `next-env.d.ts`는 후보 입력에서 제외하고
 * 그 exact 제외 목록 자체를 manifest에 남긴다.
 */

import { createHash } from "node:crypto";
import { existsSync, lstatSync, readFileSync, readdirSync, readlinkSync } from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";

const GIT_OID = /^[a-f0-9]{40}$/;
const EXCLUDED_NAMES = [".env*", ".next", "next-env.d.ts", "node_modules"];
const GIT_REPOSITORY_ENV = ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR", "GIT_OBJECT_DIRECTORY", "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_NAMESPACE", "GIT_PREFIX"];
// 저장소 지정 환경 변수는 cwd 를 무시한다 — git 호출은 이를 물려받지 않는다.
export const gitEnv = () => Object.fromEntries(Object.entries(process.env).filter(([key]) => !GIT_REPOSITORY_ENV.includes(key)));

function runGit(root, args) {
  const result = spawnSync("git", args, {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
    env: gitEnv(),
  });
  if (result.status !== 0) {
    throw new Error(result.stderr.trim() || `git ${args.join(" ")} 실패`);
  }
  return result.stdout.trim();
}

function assertOid(label, value) {
  if (!GIT_OID.test(value)) throw new Error(`${label}는 40자리 Git OID여야 합니다`);
}

export function resolveSourceSelection(root, phase) {
  if (phase !== "commit" && phase !== "staged") {
    throw new Error("N13 source phase는 commit 또는 staged여야 합니다");
  }
  const head = runGit(root, ["rev-parse", "HEAD"]);
  const tree = phase === "staged"
    ? runGit(root, ["write-tree"])
    : runGit(root, ["rev-parse", `${head}^{tree}`]);
  assertOid("HEAD", head);
  assertOid("tree", tree);
  return { phase, head, tree };
}

export function assertSourceSelection(root, phase, expectedHead, expectedTree) {
  assertOid("expected HEAD", expectedHead);
  assertOid("expected tree", expectedTree);
  const actual = resolveSourceSelection(root, phase);
  if (actual.head !== expectedHead) {
    throw new Error(`N13 HEAD drift: expected ${expectedHead}, actual ${actual.head}`);
  }
  if (actual.tree !== expectedTree) {
    throw new Error(`N13 tree drift: expected ${expectedTree}, actual ${actual.tree}`);
  }
  return actual;
}

function gitBlobOid(buffer) {
  const header = Buffer.from(`blob ${buffer.length}\0`);
  return createHash("sha1").update(header).update(buffer).digest("hex");
}

export function verifyRuntimeSources(root, tree, relativePaths) {
  return [...relativePaths].sort().map((relativePath) => {
    const normalized = relativePath.split(path.sep).join("/");
    const expectedBlob = runGit(root, ["rev-parse", `${tree}:${normalized}`]);
    const absolutePath = path.join(root, normalized);
    if (!existsSync(absolutePath)) throw new Error(`N13 runtime source 누락: ${normalized}`);
    const bytes = readFileSync(absolutePath);
    const actualBlob = gitBlobOid(bytes);
    if (actualBlob !== expectedBlob) {
      throw new Error(`N13 runtime source drift: ${normalized}`);
    }
    return {
      path: normalized,
      git_blob_sha1: actualBlob,
      content_sha256: createHash("sha256").update(bytes).digest("hex"),
      bytes: bytes.length,
    };
  });
}

function excluded(name) {
  return name === ".next" || name === "next-env.d.ts" || name === "node_modules" || name.startsWith(".env");
}

function walk(base, absolute, entries) {
  for (const name of readdirSync(absolute).sort()) {
    if (excluded(name)) continue;
    const current = path.join(absolute, name);
    const stat = lstatSync(current);
    if (stat.isDirectory()) {
      walk(base, current, entries);
      continue;
    }
    const relative = path.relative(base, current).split(path.sep).join("/");
    if (stat.isSymbolicLink()) {
      const target = Buffer.from(readlinkSync(current));
      entries.push({
        path: relative,
        mode: "120000",
        bytes: target.length,
        sha256: createHash("sha256").update(target).digest("hex"),
      });
      continue;
    }
    if (!stat.isFile()) throw new Error(`N13 source에 지원하지 않는 파일 형식: ${relative}`);
    const bytes = readFileSync(current);
    entries.push({
      path: relative,
      mode: (stat.mode & 0o111) === 0 ? "100644" : "100755",
      bytes: bytes.length,
      sha256: createHash("sha256").update(bytes).digest("hex"),
    });
  }
}

export function inventorySourceTree(base, roots) {
  const entries = [];
  for (const relativeRoot of [...roots].sort()) {
    const absoluteRoot = path.join(base, relativeRoot);
    if (!existsSync(absoluteRoot)) throw new Error(`N13 source root 누락: ${relativeRoot}`);
    walk(base, absoluteRoot, entries);
  }
  entries.sort((left, right) => left.path.localeCompare(right.path));
  const encoded = Buffer.from(`${JSON.stringify(entries)}\n`);
  return {
    roots: [...roots].sort(),
    excluded_names: EXCLUDED_NAMES,
    file_count: entries.length,
    byte_count: entries.reduce((sum, entry) => sum + entry.bytes, 0),
    digest_sha256: createHash("sha256").update(encoded).digest("hex"),
    entries,
  };
}

export function assertMatchingSourceTrees(expectedBase, candidateBase, roots) {
  const expected = inventorySourceTree(expectedBase, roots);
  const candidate = inventorySourceTree(candidateBase, roots);
  if (candidate.digest_sha256 !== expected.digest_sha256) {
    throw new Error(
      `N13 candidate source drift: expected ${expected.digest_sha256}, actual ${candidate.digest_sha256}`,
    );
  }
  return { expected, candidate };
}
