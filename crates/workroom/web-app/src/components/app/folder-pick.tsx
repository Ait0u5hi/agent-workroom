// A folder of this machine picked by looking, not typed: the folder shown, the folders in it to go into, Up and Home,
// and a button that takes the folder shown. It reads the same listing as Add a project's Browse (POST /api/folders),
// which lists folders only, from the machine Workroom runs on.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useState } from "react";
import { api } from "@/lib/api";
import { toast } from "@/shell/toast";

export function FolderPick({ id, use, words = "Use this folder", onCancel }: { id: string; use: (path: string) => void; words?: string; onCancel: () => void }) {
  const [dir, setDir] = useState<any>(null);
  const go = async (path?: string | null) => {
    try { setDir(await api("POST", "/api/folders", { path: path ?? undefined })); } catch (e) { toast((e as Error).message, true); }
  };
  useEffect(() => { void go(); }, []);
  if (!dir) return <div id={id} className="folder-pick dim small" aria-busy="true">Reading the folders…</div>;
  return (
    <div id={id} className="folder-pick stack">
      <div className="row">
        <button type="button" data-role="up" disabled={!dir.parent} onClick={() => void go(dir.parent)}>Up</button>
        <button type="button" data-role="home" disabled={!dir.home || dir.home === dir.path} onClick={() => void go(dir.home)}>Home</button>
        <code className="mono small grow truncate" data-role="here" title={dir.path}>{dir.path}</code>
      </div>
      <div className="ap-list folder-pick-list">
        {dir.entries.length ? dir.entries.map((e: any) => <button key={e.path} type="button" className="ap-item" data-folder={e.path} onClick={() => void go(e.path)}><span className="ap-main"><b>{e.name}</b></span></button>)
          : <div className="empty-note">No folders in here.</div>}
      </div>
      <div className="row"><span className="grow" /><button type="button" onClick={onCancel}>Cancel</button>
        <button type="button" className="primary" data-role="use" onClick={() => use(dir.path)}>{words}</button></div>
    </div>
  );
}
