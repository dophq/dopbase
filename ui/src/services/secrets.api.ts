import { apiRequest } from "./http.client";
import type { SecretEntry } from "./projects.api";

/** How a file secret's value holds the file: as it is, or base64 for binary. */
export type SecretFileEncoding = "text" | "base64";

/** Set on a version that was stored from a file. */
export interface SecretFile {
  name: string;
  encoding: SecretFileEncoding;
  /** The file's own size in bytes, before any base64. */
  size: number;
}

/** What a client sends with a value that came from a file. */
export type SecretFileInput = Pick<SecretFile, "name" | "encoding">;

/** How the server encodes a value it generates. */
export type GenerateFormat = "base62" | "hex" | "base64" | "base64url";

/** A value for the server to make: a format and the bytes of entropy. */
export interface GenerateSpec {
  format: GenerateFormat;
  bytes: number;
}

/** Metadata only — secret values are never part of a listing. */
export interface SecretMetadata {
  key: string;
  version: number;
  createdAt: string;
  updatedAt: string;
  /** Present when the current version was stored from a file. */
  file?: SecretFile;
}

export interface RevealedSecret {
  key: string;
  value: string;
  version: number;
  /** Present when this version was stored from a file. */
  file?: SecretFile;
  /**
   * Filled-in reveals only: each reference still in `value` and why
   * nothing filled it in. Left out when there are none.
   */
  unfilled?: UnfilledReference[];
}

/** A reference left as written in a filled-in value, and why. */
export type UnfilledReference = {
  /** The reference as written, `$` to `}`. */
  reference: string;
} & (
  | {
      reason:
        | "missing"
        | "file"
        | "tooLarge"
        | "valueTooLarge"
        | "environmentTooLarge";
    }
  /** `keys`: every secret in the loop, sorted. */
  | { reason: "loop"; keys: string[] }
);

/** A value filled in the way apps get it, and the references left in it. */
export interface FilledInValue {
  value: string;
  unfilled: UnfilledReference[];
}

export type ImportMode = "merge" | "replace";

export interface ImportSecretsRequest {
  mode: ImportMode;
  dryRun: boolean;
  entries: SecretEntry[];
  /**
   * `.env` editor layout (comments, ordering, empty `KEY=` slots — never
   * values). Persisted alongside a non-dry-run import.
   */
  envLayout?: string;
  /** Revision returned by the dry run being confirmed. */
  expectedRevision?: string;
  /**
   * Set by the `.env` editor, which never shows file secrets: a replace
   * keeps them, and an entry that names one is refused.
   */
  keepFiles?: boolean;
}

export interface ImportSecretsResponse {
  addedKeys: string[];
  updatedKeys: string[];
  unchangedKeys: string[];
  deletedKeys: string[];
  dryRun: boolean;
  revision: string;
  /** Updated or deleted keys that hold a file. An older server omits it. */
  fileKeys?: string[];
}

export interface CopySecretsResponse {
  /** Keys created in the target, A to Z. */
  copiedKeys: string[];
  /** Keys left alone because the target already had them. */
  skippedKeys: string[];
}

export interface ExportSecretsResponse {
  entries: SecretEntry[];
  revision: string;
  envLayout: string | null;
  /** Which exported keys are files. An older server omits it. */
  files?: Record<string, SecretFile>;
}

const base = (environmentId: string): string =>
  `/api/v1/environments/${encodeURIComponent(environmentId)}/secrets`;

export async function listSecrets(
  environmentId: string,
  signal?: AbortSignal,
): Promise<SecretMetadata[]> {
  const { data } = await apiRequest<SecretMetadata[]>(base(environmentId), {
    signal,
  });
  return data;
}

export async function getSecret(
  environmentId: string,
  key: string,
): Promise<SecretMetadata> {
  const { data } = await apiRequest<SecretMetadata>(
    `${base(environmentId)}/${encodeURIComponent(key)}`,
  );
  return data;
}

/**
 * Creates or updates a secret. With `createOnly`, the server refuses with
 * `SECRET_VERSION_CONFLICT` (409) when the key exists by then, instead of
 * overwriting a value set meanwhile. With `file`, the value is that file's
 * content (base64 when binary) and the version is tagged with its name.
 */
export async function setSecret(
  environmentId: string,
  key: string,
  value: string,
  {
    createOnly = false,
    file,
  }: { createOnly?: boolean; file?: SecretFileInput } = {},
): Promise<SecretMetadata> {
  const { data } = await apiRequest<SecretMetadata>(
    `${base(environmentId)}/${encodeURIComponent(key)}`,
    {
      method: "PUT",
      body: {
        value,
        ...(createOnly ? { createOnly } : {}),
        ...(file ? { file } : {}),
      },
    },
  );
  return data;
}

/**
 * Has the server make a random value and store it as the next version. The
 * response is metadata only: reveal the secret to read the value.
 */
export async function generateSecret(
  environmentId: string,
  key: string,
  generate: GenerateSpec,
): Promise<SecretMetadata> {
  const { data } = await apiRequest<SecretMetadata>(
    `${base(environmentId)}/${encodeURIComponent(key)}`,
    { method: "PUT", body: { generate } },
  );
  return data;
}

export async function deleteSecret(
  environmentId: string,
  key: string,
): Promise<void> {
  await apiRequest(`${base(environmentId)}/${encodeURIComponent(key)}`, {
    method: "DELETE",
  });
}

/**
 * Reveals one plaintext value. Requires recent password authentication.
 * With `resolve`, its `${KEY}` references come back filled in, as an app
 * gets them, while secret references are on.
 */
export async function revealSecret(
  environmentId: string,
  key: string,
  { resolve = false }: { resolve?: boolean } = {},
): Promise<RevealedSecret> {
  const query = resolve ? "?references=resolve" : "";
  const { data } = await apiRequest<RevealedSecret>(
    `${base(environmentId)}/${encodeURIComponent(key)}/reveal${query}`,
    { method: "POST" },
  );
  return data;
}

/**
 * The stored `.env` editor layout (comments, ordering, empty `KEY=` slots).
 * Contains no secret values, so no recent password authentication is needed.
 */
export interface EnvLayoutResponse {
  layout: string | null;
}

export async function getEnvLayout(
  environmentId: string,
): Promise<EnvLayoutResponse> {
  const { data } = await apiRequest<EnvLayoutResponse>(
    `${base(environmentId)}/layout`,
  );
  return data;
}

/**
 * Imports entries in `merge` or `replace` mode. Run with `dryRun: true` to
 * validate the batch without changing secrets. Both modes require recent
 * browser password confirmation; successful previews create an audit event.
 */
export async function importSecrets(
  environmentId: string,
  request: ImportSecretsRequest,
  signal?: AbortSignal,
): Promise<ImportSecretsResponse> {
  const { data } = await apiRequest<ImportSecretsResponse>(
    `${base(environmentId)}/import`,
    { method: "POST", body: request, signal },
  );
  return data;
}

/**
 * Exports every secret plaintext. Requires recent password authentication.
 * With `files: "exclude"`, file secrets are left out, for the `.env` editor.
 * With `references: "resolve"`, `${KEY}` references are filled in the way
 * an app gets them, when the server has them on. Without it values come
 * back as stored, which is what anything that saves them back needs.
 */
export async function exportSecrets(
  environmentId: string,
  { files, references }: { files?: "exclude"; references?: "resolve" } = {},
): Promise<ExportSecretsResponse> {
  const query = new URLSearchParams();
  if (files) query.set("files", files);
  if (references) query.set("references", references);
  const search = query.toString();
  const { data } = await apiRequest<ExportSecretsResponse>(
    `${base(environmentId)}/export${search ? `?${search}` : ""}`,
    { method: "POST" },
  );
  return data;
}

export type SecretChangeType =
  "created" | "updated" | "imported" | "rolled_back" | "legacy";

/** One stored version of a secret. Never contains the value. */
export interface SecretVersion {
  version: number;
  changeType: SecretChangeType;
  /** The version a rollback restored. */
  sourceVersion: number | null;
  actorType: string;
  actorLabel: string | null;
  createdAt: string;
  current: boolean;
  /** False once retention has removed the value. */
  restorable: boolean;
  /** Present when this version was stored from a file. */
  file?: SecretFile;
}

export interface SecretVersionPage {
  /** Newest first. */
  items: SecretVersion[];
  /** Pass as `before` for the next page; null on the last page. */
  nextBefore: number | null;
  /** How many of the newest versions keep their value. */
  retainedVersions: number;
}

export interface RollbackSecretResponse {
  key: string;
  version: number;
  sourceVersion: number;
  previousVersion: number;
  createdAt: string;
  updatedAt: string;
}

export async function listSecretVersions(
  environmentId: string,
  key: string,
  options: { before?: number; limit?: number; signal?: AbortSignal } = {},
): Promise<SecretVersionPage> {
  const params = new URLSearchParams();
  if (options.limit !== undefined) params.set("limit", String(options.limit));
  if (options.before !== undefined)
    params.set("before", String(options.before));
  const search = params.toString();
  const { data } = await apiRequest<SecretVersionPage>(
    `${base(environmentId)}/${encodeURIComponent(key)}/versions${search ? `?${search}` : ""}`,
    { signal: options.signal },
  );
  return data;
}

/** Reveals one earlier value. Requires recent password authentication. */
export async function revealSecretVersion(
  environmentId: string,
  key: string,
  version: number,
): Promise<RevealedSecret> {
  const { data } = await apiRequest<RevealedSecret>(
    `${base(environmentId)}/${encodeURIComponent(key)}/versions/${version}/reveal`,
    { method: "POST" },
  );
  return data;
}

/**
 * Saves the value of `version` as a new current version. The server refuses
 * with `SECRET_VERSION_CONFLICT` when the current version is no longer
 * `expectedVersion`. Requires recent password authentication.
 */
export async function rollbackSecret(
  environmentId: string,
  key: string,
  version: number,
  expectedVersion: number,
): Promise<RollbackSecretResponse> {
  const { data } = await apiRequest<RollbackSecretResponse>(
    `${base(environmentId)}/${encodeURIComponent(key)}/rollback`,
    { method: "POST", body: { version, expectedVersion } },
  );
  return data;
}

/**
 * Creates `keys` in `targetId` from another environment in the same
 * project. With `values`, each key gets the source's current value, copied
 * on the server and never sent here; without it each key starts empty.
 * Keys the target already has are skipped.
 */
export async function copySecrets(
  targetId: string,
  from: string,
  keys: string[],
  values: boolean,
): Promise<CopySecretsResponse> {
  const { data } = await apiRequest<CopySecretsResponse>(
    `/api/v1/environments/${encodeURIComponent(targetId)}/copy-secrets`,
    { method: "POST", body: { from, keys, values } },
  );
  return data;
}
