// @vitest-environment node
// happy-dom's FormData drops the file name given to append() for a Blob and
// names it "blob", so the master.key name can only be checked under Node.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { apiRequest } from "./http.client";
import * as bootstrap from "./bootstrap.api";

vi.mock("./http.client", () => ({ apiRequest: vi.fn() }));

const request = vi.mocked(apiRequest);

beforeEach(() => {
  request.mockReset();
  request.mockResolvedValue({ message: "OK", data: {} });
});

describe("bootstrap api", () => {
  it("fetches the status", async () => {
    await bootstrap.fetchBootstrapStatus();
    expect(request).toHaveBeenCalledWith("/api/v1/bootstrap/status");
  });

  it("shares one status request between callers that ask at once", async () => {
    request.mockResolvedValueOnce({ message: "OK", data: { state: "ready" } });

    const [first, second] = await Promise.all([
      bootstrap.fetchBootstrapStatus(),
      bootstrap.fetchBootstrapStatus(),
    ]);

    expect(request).toHaveBeenCalledTimes(1);
    expect([first, second]).toEqual([{ state: "ready" }, { state: "ready" }]);
  });

  it("asks again once the earlier status request has settled", async () => {
    request.mockResolvedValueOnce({
      message: "OK",
      data: { state: "setupRequired" },
    });
    request.mockResolvedValueOnce({ message: "OK", data: { state: "ready" } });

    await bootstrap.fetchBootstrapStatus();

    expect(await bootstrap.fetchBootstrapStatus()).toEqual({ state: "ready" });
  });

  it("creates the first admin without a session", async () => {
    await bootstrap.bootstrapAdmin({
      setupToken: "t",
      email: "root@dopbase.com",
      password: "pw",
    });
    expect(request).toHaveBeenCalledWith("/api/v1/bootstrap/admin", {
      method: "POST",
      body: { setupToken: "t", email: "root@dopbase.com", password: "pw" },
      anonymous: true,
    });
  });

  describe("bootstrapRestore", () => {
    const backup = new File(["db"], "b.db");

    async function restore(masterKey?: File | string): Promise<FormData> {
      await bootstrap.bootstrapRestore(backup, " tok ", masterKey);
      const [path, options] = request.mock.calls[0] ?? [];
      expect(path).toBe("/api/v1/bootstrap/restore");
      expect(options).toMatchObject({ method: "POST", anonymous: true });
      return options?.body as FormData;
    }

    it("sends the trimmed token before the file when there is no key", async () => {
      const body = await restore();
      expect([...body.keys()]).toEqual(["setup_token", "file"]);
      expect(body.get("setup_token")).toBe("tok");
      expect(body.get("file")).toBe(backup);
    });

    it("sends a pasted key trimmed, as a master.key file after the backup", async () => {
      const body = await restore(" abc ");
      expect([...body.keys()]).toEqual(["setup_token", "file", "master_key"]);
      const key = body.get("master_key") as File;
      expect(key).toBeInstanceOf(File);
      expect(key.name).toBe("master.key");
      await expect(key.text()).resolves.toBe("abc");
    });

    it("sends a picked key file as it is", async () => {
      const keyFile = new File(["k"], "prod.key");
      const body = await restore(keyFile);
      expect([...body.keys()]).toEqual(["setup_token", "file", "master_key"]);
      const key = body.get("master_key") as File;
      expect(key.name).toBe("prod.key");
      await expect(key.text()).resolves.toBe("k");
    });
  });
});
