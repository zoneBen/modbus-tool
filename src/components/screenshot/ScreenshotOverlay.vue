<script setup lang="ts">
import {
  ArrowUpRight,
  Check,
  Circle,
  Copy,
  Download,
  Grid3X3,
  Pencil,
  RotateCcw,
  Square,
  Type,
  Undo2,
  X,
} from "@lucide/vue";
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import { ipc } from "@/lib/ipc";
import { useScreenshotStore } from "@/stores/screenshot";
import { toToolError } from "@/types/tools";

type Tool = "rect" | "ellipse" | "mosaic" | "arrow" | "pen" | "text";
interface Point {
  x: number;
  y: number;
}
interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}
interface Annotation {
  tool: Tool;
  start: Point;
  end: Point;
  points?: Point[];
  color: string;
  width: number;
  text?: string;
  fontSize?: number;
}

const { t } = useI18n();
const screenshot = useScreenshotStore();
const canvas = ref<HTMLCanvasElement | null>(null);
const textInput = ref<{ x: number; y: number; value: string; fontSize: number } | null>(null);
const textField = ref<HTMLInputElement | null>(null);
const phase = ref<"select" | "edit">("select");
const selection = ref<Rect | null>(null);
const annotations = ref<Annotation[]>([]);
const tool = ref<Tool>("rect");
const color = ref("#ff3b30");
const strokeWidth = ref(4);
const busy = ref(false);
const message = ref<string | null>(null);
const cursor = ref<Point | null>(null);

let base: HTMLCanvasElement | null = null;
let dragStart: Point | null = null;
let current: Point | null = null;
let penPoints: Point[] = [];

const colors = ["#ff3b30", "#ff9500", "#ffd60a", "#34c759", "#0a84ff", "#ffffff", "#111111"];
const widths = [2, 4, 8];

const tools: Array<{ id: Tool; icon: typeof Square; labelKey: string }> = [
  { id: "rect", icon: Square, labelKey: "screenshot.toolRect" },
  { id: "ellipse", icon: Circle, labelKey: "screenshot.toolEllipse" },
  { id: "mosaic", icon: Grid3X3, labelKey: "screenshot.toolMosaic" },
  { id: "arrow", icon: ArrowUpRight, labelKey: "screenshot.toolArrow" },
  { id: "pen", icon: Pencil, labelKey: "screenshot.toolPen" },
  { id: "text", icon: Type, labelKey: "screenshot.toolText" },
];

function normalizeRect(start: Point, end: Point): Rect {
  return {
    x: Math.min(start.x, end.x),
    y: Math.min(start.y, end.y),
    w: Math.abs(end.x - start.x),
    h: Math.abs(end.y - start.y),
  };
}

function canvasPoint(event: PointerEvent): Point {
  const element = canvas.value;
  if (!element) return { x: 0, y: 0 };
  const rect = element.getBoundingClientRect();
  return {
    x: ((event.clientX - rect.left) / rect.width) * element.width,
    y: ((event.clientY - rect.top) / rect.height) * element.height,
  };
}

function insideSelection(point: Point): boolean {
  const area = selection.value;
  if (!area) return false;
  return (
    point.x >= area.x &&
    point.x <= area.x + area.w &&
    point.y >= area.y &&
    point.y <= area.y + area.h
  );
}

function drawArrow(ctx: CanvasRenderingContext2D, start: Point, end: Point, width: number): void {
  ctx.beginPath();
  ctx.moveTo(start.x, start.y);
  ctx.lineTo(end.x, end.y);
  ctx.stroke();
  const angle = Math.atan2(end.y - start.y, end.x - start.x);
  const head = Math.max(14, width * 4);
  ctx.beginPath();
  ctx.moveTo(end.x, end.y);
  ctx.lineTo(
    end.x - head * Math.cos(angle - Math.PI / 6),
    end.y - head * Math.sin(angle - Math.PI / 6),
  );
  ctx.moveTo(end.x, end.y);
  ctx.lineTo(
    end.x - head * Math.cos(angle + Math.PI / 6),
    end.y - head * Math.sin(angle + Math.PI / 6),
  );
  ctx.stroke();
}

function drawMosaic(
  ctx: CanvasRenderingContext2D,
  area: Rect,
  offsetX: number,
  offsetY: number,
): void {
  if (!base || area.w < 2 || area.h < 2) return;
  const block = 14;
  const tiny = document.createElement("canvas");
  const tinyWidth = Math.max(1, Math.round(area.w / block));
  const tinyHeight = Math.max(1, Math.round(area.h / block));
  tiny.width = tinyWidth;
  tiny.height = tinyHeight;
  const tinyCtx = tiny.getContext("2d");
  if (!tinyCtx) return;
  tinyCtx.imageSmoothingEnabled = false;
  tinyCtx.drawImage(base, area.x, area.y, area.w, area.h, 0, 0, tinyWidth, tinyHeight);
  ctx.save();
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(
    tiny,
    0,
    0,
    tinyWidth,
    tinyHeight,
    area.x - offsetX,
    area.y - offsetY,
    area.w,
    area.h,
  );
  ctx.restore();
}

function drawAnnotation(
  ctx: CanvasRenderingContext2D,
  annotation: Annotation,
  offsetX = 0,
  offsetY = 0,
): void {
  const start = { x: annotation.start.x - offsetX, y: annotation.start.y - offsetY };
  const end = { x: annotation.end.x - offsetX, y: annotation.end.y - offsetY };
  const area = normalizeRect(start, end);
  ctx.save();
  ctx.strokeStyle = annotation.color;
  ctx.fillStyle = annotation.color;
  ctx.lineWidth = annotation.width;
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  switch (annotation.tool) {
    case "rect":
      ctx.strokeRect(area.x, area.y, area.w, area.h);
      break;
    case "ellipse":
      ctx.beginPath();
      ctx.ellipse(
        area.x + area.w / 2,
        area.y + area.h / 2,
        Math.max(1, area.w / 2),
        Math.max(1, area.h / 2),
        0,
        0,
        Math.PI * 2,
      );
      ctx.stroke();
      break;
    case "arrow":
      drawArrow(ctx, start, end, annotation.width);
      break;
    case "pen": {
      const points = annotation.points ?? [annotation.start, annotation.end];
      if (points.length < 2) break;
      ctx.beginPath();
      ctx.moveTo(points[0].x - offsetX, points[0].y - offsetY);
      for (const point of points.slice(1)) {
        ctx.lineTo(point.x - offsetX, point.y - offsetY);
      }
      ctx.stroke();
      break;
    }
    case "text":
      ctx.font = `${annotation.fontSize ?? 24}px "Microsoft YaHei", "Segoe UI", sans-serif`;
      ctx.textBaseline = "bottom";
      ctx.fillText(annotation.text ?? "", start.x, start.y);
      break;
    case "mosaic":
      drawMosaic(ctx, area, offsetX, offsetY);
      break;
  }
  ctx.restore();
}

function drawHandles(ctx: CanvasRenderingContext2D, area: Rect): void {
  const size = 8;
  const points = [
    [area.x, area.y],
    [area.x + area.w / 2, area.y],
    [area.x + area.w, area.y],
    [area.x + area.w, area.y + area.h / 2],
    [area.x + area.w, area.y + area.h],
    [area.x + area.w / 2, area.y + area.h],
    [area.x, area.y + area.h],
    [area.x, area.y + area.h / 2],
  ];
  ctx.save();
  ctx.fillStyle = "#ffffff";
  ctx.strokeStyle = "rgba(0,0,0,0.45)";
  ctx.lineWidth = 1;
  for (const [x, y] of points) {
    ctx.beginPath();
    ctx.rect(x - size / 2, y - size / 2, size, size);
    ctx.fill();
    ctx.stroke();
  }
  ctx.restore();
}

function redraw(): void {
  const element = canvas.value;
  const context = element?.getContext("2d");
  if (!element || !context || !base) return;
  const width = element.width;
  const height = element.height;
  context.clearRect(0, 0, width, height);
  context.drawImage(base, 0, 0);
  const area = selection.value;

  if (phase.value === "select") {
    context.fillStyle = "rgba(0, 0, 0, 0.38)";
    context.fillRect(0, 0, width, height);
    if (cursor.value) {
      context.save();
      context.strokeStyle = "rgba(255,255,255,0.55)";
      context.lineWidth = 1;
      context.setLineDash([6, 5]);
      context.beginPath();
      context.moveTo(cursor.value.x, 0);
      context.lineTo(cursor.value.x, height);
      context.moveTo(0, cursor.value.y);
      context.lineTo(width, cursor.value.y);
      context.stroke();
      context.restore();
    }
    if (dragStart && current) {
      const preview = normalizeRect(dragStart, current);
      context.save();
      context.strokeStyle = "#ffffff";
      context.lineWidth = 2;
      context.strokeRect(preview.x, preview.y, preview.w, preview.h);
      context.restore();
    }
    return;
  }

  if (!area) return;
  context.save();
  context.fillStyle = "rgba(0, 0, 0, 0.5)";
  context.fillRect(0, 0, width, height);
  context.clearRect(area.x, area.y, area.w, area.h);
  context.drawImage(base, area.x, area.y, area.w, area.h, area.x, area.y, area.w, area.h);
  context.beginPath();
  context.rect(area.x, area.y, area.w, area.h);
  context.clip();
  for (const annotation of annotations.value) {
    drawAnnotation(context, annotation);
  }
  if (dragStart && current) {
    const preview: Annotation = {
      tool: tool.value,
      start: dragStart,
      end: current,
      points: tool.value === "pen" ? [...penPoints] : undefined,
      color: color.value,
      width: strokeWidth.value,
    };
    drawAnnotation(context, preview);
  }
  context.restore();
  context.save();
  context.strokeStyle = "#ffffff";
  context.lineWidth = 2;
  context.strokeRect(area.x, area.y, area.w, area.h);
  drawHandles(context, area);
  context.restore();

  const badge = `${Math.round(area.w)} × ${Math.round(area.h)}`;
  context.save();
  context.font = '600 14px "Segoe UI", sans-serif';
  const metrics = context.measureText(badge);
  const padding = 6;
  context.fillStyle = "rgba(0,0,0,0.68)";
  context.fillRect(area.x, area.y - 28, metrics.width + padding * 2, 24);
  context.fillStyle = "#ffffff";
  context.fillText(badge, area.x + padding, area.y - 10);
  context.restore();
}

function onPointerDown(event: PointerEvent): void {
  if (phase.value === "select") {
    dragStart = canvasPoint(event);
    current = dragStart;
    canvas.value?.setPointerCapture(event.pointerId);
    redraw();
    return;
  }
  if (!insideSelection(canvasPoint(event))) return;
  const point = canvasPoint(event);
  if (tool.value === "text") {
    textInput.value = {
      x: point.x,
      y: point.y,
      value: "",
      fontSize: Math.max(18, strokeWidth.value * 5 + 8),
    };
    void nextTick(() => textField.value?.focus());
    return;
  }
  dragStart = point;
  current = point;
  penPoints = tool.value === "pen" ? [point] : [];
  canvas.value?.setPointerCapture(event.pointerId);
  redraw();
}

function onPointerMove(event: PointerEvent): void {
  cursor.value = canvasPoint(event);
  if (dragStart && current) {
    current = cursor.value;
    if (tool.value === "pen") penPoints.push(current);
  }
  redraw();
}

function onPointerUp(event: PointerEvent): void {
  if (phase.value === "select") {
    if (dragStart && current) {
      const area = normalizeRect(dragStart, current);
      if (area.w > 8 && area.h > 8) {
        selection.value = area;
        annotations.value = [];
        phase.value = "edit";
      }
    }
    dragStart = null;
    current = null;
    redraw();
    return;
  }
  if (!dragStart || !current) return;
  const start = dragStart;
  const end = current;
  const area = normalizeRect(start, end);
  const enough = tool.value === "pen" ? penPoints.length > 2 : area.w > 2 || area.h > 2;
  if (enough) {
    annotations.value = [
      ...annotations.value,
      {
        tool: tool.value,
        start,
        end,
        points: tool.value === "pen" ? [...penPoints] : undefined,
        color: color.value,
        width: strokeWidth.value,
      },
    ];
  }
  dragStart = null;
  current = null;
  penPoints = [];
  redraw();
  if (event.pointerId) canvas.value?.releasePointerCapture(event.pointerId);
}

function commitText(): void {
  const input = textInput.value;
  if (input && input.value.trim()) {
    annotations.value = [
      ...annotations.value,
      {
        tool: "text",
        start: { x: input.x, y: input.y },
        end: { x: input.x, y: input.y },
        color: color.value,
        width: strokeWidth.value,
        text: input.value.trim(),
        fontSize: input.fontSize,
      },
    ];
  }
  textInput.value = null;
  redraw();
}

function undo(): void {
  if (annotations.value.length) {
    annotations.value = annotations.value.slice(0, -1);
    redraw();
  }
}

function reselect(): void {
  phase.value = "select";
  selection.value = null;
  annotations.value = [];
  dragStart = null;
  current = null;
  redraw();
}

function renderExport(): HTMLCanvasElement | null {
  const area = selection.value;
  if (!area) return null;
  const output = document.createElement("canvas");
  output.width = Math.max(1, Math.round(area.w));
  output.height = Math.max(1, Math.round(area.h));
  const context = output.getContext("2d");
  if (!context || !base) return null;
  context.drawImage(base, area.x, area.y, area.w, area.h, 0, 0, area.w, area.h);
  context.save();
  context.beginPath();
  context.rect(0, 0, area.w, area.h);
  context.clip();
  for (const annotation of annotations.value) {
    drawAnnotation(context, annotation, area.x, area.y);
  }
  context.restore();
  return output;
}

async function copyImage(): Promise<void> {
  const output = renderExport();
  if (!output) return;
  busy.value = true;
  try {
    await ipc.toolScreenshotCopy(output.toDataURL("image/png"));
    toast.success(t("screenshot.copied"));
    await screenshot.finish();
  } catch (cause: unknown) {
    message.value = toToolError(cause).detail;
  } finally {
    busy.value = false;
  }
}

async function saveImage(): Promise<void> {
  const output = renderExport();
  if (!output) return;
  const now = new Date();
  const stamp = `${now.getFullYear()}${String(now.getMonth() + 1).padStart(2, "0")}${String(
    now.getDate(),
  ).padStart(2, "0")}-${String(now.getHours()).padStart(2, "0")}${String(now.getMinutes()).padStart(
    2,
    "0",
  )}${String(now.getSeconds()).padStart(2, "0")}`;
  const path = await ipc.pickSavePath(`screenshot-${stamp}.png`);
  if (!path) return;
  busy.value = true;
  try {
    await ipc.saveBase64File(path, output.toDataURL("image/png"));
    toast.success(t("screenshot.saved"));
    await screenshot.finish();
  } catch (cause: unknown) {
    message.value = toToolError(cause).detail;
  } finally {
    busy.value = false;
  }
}

function onKeyDown(event: KeyboardEvent): void {
  if (event.key === "Escape") {
    event.preventDefault();
    if (textInput.value) {
      textInput.value = null;
      redraw();
    } else {
      void screenshot.cancel();
    }
    return;
  }
  if (
    (event.ctrlKey || event.metaKey) &&
    event.key.toLowerCase() === "c" &&
    phase.value === "edit"
  ) {
    event.preventDefault();
    void copyImage();
  }
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "z") {
    event.preventDefault();
    undo();
  }
}

watch(
  () => screenshot.capture,
  (capture) => {
    if (!capture) return;
    const image = new Image();
    image.onload = () => {
      base = document.createElement("canvas");
      base.width = capture.width;
      base.height = capture.height;
      base.getContext("2d")?.drawImage(image, 0, 0);
      if (canvas.value) {
        canvas.value.width = capture.width;
        canvas.value.height = capture.height;
      }
      phase.value = "select";
      selection.value = null;
      annotations.value = [];
      redraw();
    };
    image.src = capture.dataUrl;
  },
  { immediate: true },
);

onMounted(() => {
  window.addEventListener("keydown", onKeyDown);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKeyDown);
});
</script>

<template>
  <div class="fixed inset-0 z-[9999] select-none overflow-hidden bg-black" @contextmenu.prevent>
    <canvas
      ref="canvas"
      class="absolute inset-0 size-full touch-none"
      :class="phase === 'edit' ? 'cursor-crosshair' : 'cursor-crosshair'"
      @pointerdown="onPointerDown"
      @pointermove="onPointerMove"
      @pointerup="onPointerUp"
      @pointercancel="onPointerUp"
    />

    <div
      v-if="phase === 'select'"
      class="pointer-events-none absolute left-1/2 top-5 -translate-x-1/2 rounded-full border border-white/20 bg-black/65 px-4 py-1.5 text-[12px] text-white/90 backdrop-blur"
    >
      {{ t("screenshot.selectHint") }}
    </div>

    <div
      v-else
      class="absolute inset-x-0 bottom-6 flex flex-col items-center gap-2 px-4"
      @pointerdown.stop
    >
      <div
        class="flex flex-wrap items-center gap-1 rounded-2xl border border-white/15 bg-[#11151c]/92 p-1.5 shadow-2xl shadow-black/40 backdrop-blur"
      >
        <button
          v-for="item in tools"
          :key="item.id"
          type="button"
          class="flex size-8 items-center justify-center rounded-lg text-white/70 transition-colors hover:bg-white/10 hover:text-white"
          :class="tool === item.id ? 'bg-white/15 text-white' : ''"
          :title="t(item.labelKey)"
          @click="tool = item.id"
        >
          <component :is="item.icon" class="size-4" />
        </button>
        <span class="mx-1 h-6 w-px bg-white/15" />
        <button
          v-for="value in widths"
          :key="value"
          type="button"
          class="flex size-8 items-center justify-center rounded-lg hover:bg-white/10"
          :class="strokeWidth === value ? 'bg-white/15' : ''"
          :title="`${value}px`"
          @click="strokeWidth = value"
        >
          <span
            class="rounded-full bg-white"
            :style="{
              width: `${Math.min(16, value + 4)}px`,
              height: `${Math.min(16, value + 4)}px`,
            }"
          />
        </button>
        <span class="mx-1 h-6 w-px bg-white/15" />
        <button
          v-for="value in colors"
          :key="value"
          type="button"
          class="size-6 rounded-full border-2 transition-transform hover:scale-110"
          :class="color === value ? 'border-white' : 'border-white/20'"
          :style="{ backgroundColor: value }"
          @click="color = value"
        />
      </div>

      <div
        class="flex items-center gap-1 rounded-2xl border border-white/15 bg-[#11151c]/92 p-1.5 shadow-2xl shadow-black/40 backdrop-blur"
      >
        <button
          type="button"
          class="flex h-8 items-center gap-1 rounded-lg px-2.5 text-[11px] text-white/75 hover:bg-white/10 hover:text-white disabled:opacity-40"
          :disabled="!annotations.length"
          @click="undo"
        >
          <Undo2 class="size-3.5" />
          {{ t("screenshot.undo") }}
        </button>
        <button
          type="button"
          class="flex h-8 items-center gap-1 rounded-lg px-2.5 text-[11px] text-white/75 hover:bg-white/10 hover:text-white"
          @click="reselect"
        >
          <RotateCcw class="size-3.5" />
          {{ t("screenshot.reselect") }}
        </button>
        <button
          type="button"
          class="flex h-8 items-center gap-1 rounded-lg px-2.5 text-[11px] text-white/75 hover:bg-white/10 hover:text-white"
          @click="screenshot.cancel()"
        >
          <X class="size-3.5" />
          {{ t("screenshot.cancel") }}
        </button>
        <span class="mx-1 h-6 w-px bg-white/15" />
        <button
          type="button"
          class="flex h-8 items-center gap-1 rounded-lg px-2.5 text-[11px] text-white/75 hover:bg-white/10 hover:text-white"
          @click="saveImage"
        >
          <Download class="size-3.5" />
          {{ t("screenshot.save") }}
        </button>
        <button
          type="button"
          class="flex h-8 items-center gap-1 rounded-lg bg-signal px-3 text-[11px] font-medium text-background hover:opacity-90 disabled:opacity-50"
          :disabled="busy"
          @click="copyImage"
        >
          <Copy class="size-3.5" />
          {{ t("screenshot.copy") }}
        </button>
      </div>

      <p v-if="message" class="rounded-lg bg-black/70 px-3 py-1 text-[11px] text-error">
        {{ message }}
      </p>
      <p class="text-[10px] text-white/45">
        <Check class="mr-1 inline size-3 text-signal" />
        Ctrl+C {{ t("screenshot.copy") }} · Esc {{ t("screenshot.cancel") }} · Ctrl+Z
        {{ t("screenshot.undo") }}
      </p>
    </div>

    <input
      v-if="textInput"
      ref="textField"
      data-screenshot-text
      v-model="textInput.value"
      class="absolute z-10 min-w-[120px] rounded border border-signal bg-black/70 px-2 py-1 text-white outline-none"
      :style="{
        left: `${(textInput.x / (canvas?.width || 1)) * 100}%`,
        top: `${(textInput.y / (canvas?.height || 1)) * 100}%`,
        transform: 'translateY(-100%)',
        fontSize: `${textInput.fontSize}px`,
        color: color,
      }"
      @keydown.enter.prevent="commitText"
      @keydown.esc.stop.prevent="
        textInput = null;
        redraw();
      "
      @blur="commitText"
      @pointerdown.stop
    />
  </div>
</template>
