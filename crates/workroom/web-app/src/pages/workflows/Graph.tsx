import { memo, useEffect, useMemo, useRef, useState } from "react";
import {
  Background, BackgroundVariant, Controls, Handle, MarkerType, NodeChangeset, Position, ReactFlow, useReactFlow,
  type Connection, type Edge as FlowEdge, type Node, type NodeProps,
} from "@xyflow/react";
import { Flag, Lock } from "lucide-react";
import { AgentAvatar } from "@/components/workbench/agent-avatar";
import { cn } from "@/lib/utils";
import { CATEGORY_DOT } from "../../lib/workflows";
import type { Edge, Step } from "../../lib/workflowText";

export type Positions = Record<string, { x: number; y: number }>;
type StepData = { step: Step; start: boolean; agentName: string };
type StepNode = Node<StepData, "step">;

const W = 200;
export const GAP_X = 236, GAP_Y = 120;

// Where a box goes that the person has not placed yet: in rows by the arrows that go forward in the file (each step
// one row below the furthest step that leads to it), the start on top; a row's boxes in the file's order. Boxes
// placed by hand stay; new ones go below them.
export function placeMissing(steps: Step[], edges: Edge[], start: string, placed: Positions): Positions {
  const out: Positions = { ...placed };
  const missing = steps.filter((s) => !out[s.id]);
  if (!missing.length) return out;
  const order = new Map(steps.map((s, i) => [s.id, i]));
  const col = new Map<string, number>();
  for (const s of steps) {
    const into = edges.filter((e) => e.to === s.id && (order.get(e.from) ?? Infinity) < order.get(s.id)!);
    const from = into.map((e) => (col.get(e.from) ?? 0) + 1);
    col.set(s.id, from.length ? Math.max(...from) : s.id === start || !order.has(start) ? 0 : 1);
  }
  if (order.has(start)) for (const s of steps) if (s.id !== start && col.get(s.id) === 0) col.set(s.id, 1);
  const rows = new Map<number, number>();
  const anyPlaced = Object.keys(placed).length > 0;
  const below = anyPlaced ? Math.max(...Object.values(placed).map((p) => p.y)) + GAP_Y * 1.5 : 0;
  for (const s of missing) {
    const c = col.get(s.id) ?? 0;
    const row = rows.get(c) ?? 0;
    rows.set(c, row + 1);
    out[s.id] = { x: row * GAP_X, y: below + c * GAP_Y };
  }
  return out;
}

const StepBox = memo(function StepBox({ data, selected }: NodeProps<StepNode>) {
  const { step, start, agentName } = data;
  return (
    <div
      data-step={step.id}
      className={cn(
        "wf-step group relative rounded-xl border bg-card px-3 py-2.5 text-card-foreground wb-lift",
        "motion-safe:transition-[box-shadow,border-color] motion-safe:duration-[var(--wb-dur-micro)]",
        selected ? "border-primary ring-2 ring-primary/40" : "border-border hover:border-primary/40",
      )}
      style={{ width: W }}
    >
      <Handle type="target" position={Position.Top} aria-label={`Into ${step.name}`} />
      <div className="flex items-center gap-2">
        <span aria-hidden className={cn("size-2 shrink-0 rounded-full", CATEGORY_DOT[step.category] ?? "bg-muted-foreground")} />
        <span className="min-w-0 flex-1 truncate text-sm font-semibold" title={step.name}>{step.name || step.id}</span>
        {step.manual === false && <Lock className="size-3.5 shrink-0 text-muted-foreground" aria-label="Only the workflow moves items here" />}
      </div>
      <div className="mt-1.5 flex items-center gap-2">
        <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">{step.id}</span>
        {start && <span className="inline-flex items-center gap-1 rounded-full bg-primary/10 px-1.5 py-0.5 text-[10px] font-semibold text-primary"><Flag className="size-3" />Start</span>}
        {agentName && <AgentAvatar name={agentName} className="size-5 text-[9px]" />}
      </div>
      <Handle type="source" position={Position.Bottom} aria-label={`Out of ${step.name}: drag to another step to add an outcome`} />
      {/* Where an arrow back to an earlier step leaves and comes in, at the box's side, so it does not cross the others. */}
      <Handle id="back-out" type="source" position={Position.Right} isConnectable={false} className="wf-handle-quiet" />
      <Handle id="back-in" type="target" position={Position.Right} isConnectable={false} className="wf-handle-quiet" />
    </div>
  );
});
const nodeTypes = { step: StepBox };

// When a step comes or goes, the view takes in every box again, so a new one is never drawn out of sight.
function FollowSteps({ ids }: { ids: string }) {
  const { fitView } = useReactFlow();
  const first = useRef(true);
  useEffect(() => {
    if (first.current) { first.current = false; return; }
    const t = setTimeout(() => void fitView({ padding: 0.12, maxZoom: 1, minZoom: 0.75, duration: 200 }), 60);
    return () => clearTimeout(t);
  }, [ids, fitView]);
  return null;
}

export function Graph({ steps, edges, start, positions, agents, selected, readOnly, onSelect, onMoved, onConnect, onEdgeClick }: {
  steps: Step[]; edges: Edge[]; start: string; positions: Positions; agents: Record<string, string>; selected: string | null;
  readOnly: boolean; onSelect: (id: string | null) => void; onMoved: (p: Positions) => void;
  onConnect: (from: string, to: string) => void; onEdgeClick: (from: string) => void;
}) {
  const [nodes, setNodes] = useState<StepNode[]>([]);
  const placed = useMemo(() => placeMissing(steps, edges, start, positions), [steps, edges, start, positions]);
  // The boxes follow the text; a box the person is dragging keeps where the drag has it.
  useEffect(() => {
    setNodes((was) => steps.map((s) => {
      const old = was.find((n) => n.id === s.id);
      return {
        id: s.id, type: "step", position: old?.dragging ? old.position : placed[s.id], selected: s.id === selected,
        data: { step: s, start: s.id === start, agentName: s.agent ? agents[s.agent] ?? s.agent : "" }, dragging: old?.dragging,
      };
    }));
  }, [steps, placed, start, selected, agents]);
  const flowEdges = useMemo<FlowEdge[]>(() => edges.filter((e) => steps.some((s) => s.id === e.to)).map((e, i) => {
    const back = (placed[e.to]?.y ?? 0) <= (placed[e.from]?.y ?? 0) + 8 || e.to === e.from;
    return {
    id: `${e.from}-${e.kind}-${e.word}-${i}`, source: e.from, target: e.to,
    ...(back ? { sourceHandle: "back-out", targetHandle: "back-in", type: "smoothstep" } : {}),
    label: e.kind === "outcome" ? e.word : e.kind === "on_cap" ? "too many visits" : "moves on",
    className: cn("wf-edge", e.kind !== "outcome" && "wf-edge-auto"),
    markerEnd: { type: MarkerType.ArrowClosed, color: "var(--muted-foreground)", width: 16, height: 16 },
    data: { from: e.from },
  }; }), [edges, steps, placed]);
  const nodesRef = useRef(nodes);
  nodesRef.current = nodes;
  return (
    <ReactFlow<StepNode>
      nodes={nodes}
      edges={flowEdges}
      nodeTypes={nodeTypes}
      onNodesChange={(c: NodeChangeset<StepNode>) => setNodes((n) => new NodeChangeset<StepNode>(c.toArray().filter((x) => x.type !== "remove" && x.type !== "select")).applyTo(n))}
      onNodeDragStop={() => onMoved(Object.fromEntries(nodesRef.current.map((n) => [n.id, { x: Math.round(n.position.x), y: Math.round(n.position.y) }])))}
      onNodeClick={(_, n) => onSelect(n.id)}
      onPaneClick={() => onSelect(null)}
      onEdgeClick={(_, e) => onEdgeClick(e.source)}
      onConnect={(c: Connection) => { if (!readOnly && c.source && c.target) onConnect(c.source, c.target); }}
      nodesConnectable={!readOnly}
      deleteKeyCode={null}
      fitView
      fitViewOptions={{ padding: 0.12, maxZoom: 1, minZoom: 0.75 }}
      minZoom={0.2}
      maxZoom={1.75}
      proOptions={{ hideAttribution: false }}
      className="wf-graph"
    >
      <Background variant={BackgroundVariant.Dots} gap={20} size={1} />
      <Controls showInteractive={false} position="bottom-left" />
      <FollowSteps ids={steps.map((s) => s.id).join(" ")} />
    </ReactFlow>
  );
}
