package dev.onyx;

import java.awt.Font;
import java.awt.Graphics2D;
import java.awt.RenderingHints;
import java.awt.image.BufferedImage;
import java.io.*;
import java.nio.*;
import java.text.SimpleDateFormat;
import java.util.*;
import java.util.List;
import org.lwjgl.BufferUtils;
import org.lwjgl.input.Keyboard;
import org.lwjgl.input.Mouse;
import org.lwjgl.opengl.*;

/** HUD, Click GUI (Right Shift), ispettore (click destro) ed editor HUD. */
public final class Overlay {
    private static final int HUD = 0, FEATURE = 1, GAME = 2;
    private static final int SNAP_TOLERANCE = 5;

    private static final class Module {
        final String id, name, info;
        final int kind, category, dx, dy, defaultAlpha;
        final boolean defaultOn;
        boolean on, bgOn;
        int x, y, w, h, bgColor, bgAlpha, cornerRadius, textColor, accentColor, borderWidth, modScale;
        float hover;

        Module(String id, String name, String info, int kind, int category, boolean on, int x, int y, int alpha) {
            this.id = id; this.name = name; this.info = info; this.kind = kind; this.category = category;
            this.defaultOn = on; this.on = on; this.dx = x; this.dy = y; this.x = x; this.y = y; this.defaultAlpha = alpha;
            resetStyle();
        }

        void resetStyle() {
            bgOn = true;
            bgColor = kind == GAME ? 0x000000 : 0x0B0B0E;
            bgAlpha = defaultAlpha;
            cornerRadius = 6;
            textColor = 0xF4F4F5;
            accentColor = 0x00E5FF;
            borderWidth = 0;
            modScale = 100;
        }
    }

    private static final Module KEYS = new Module("keystrokes", "Keystrokes", "WASD, Spazio e mouse", HUD, 1, true, 8, 90, 72);
    private static final Module CPS = new Module("cps", "CPS", "Clic al secondo", HUD, 1, true, 8, 34, 72);
    private static final Module FPS = new Module("fps", "FPS", "Fotogrammi al secondo", HUD, 1, true, 8, 8, 72);
    private static final Module CLOCK = new Module("clock", "Orologio", "Ora locale", HUD, 1, false, 120, 8, 72);
    private static final Module SESSION = new Module("session", "Tempo di gioco", "Durata sessione", HUD, 1, false, 120, 34, 72);
    private static final Module MEMORY = new Module("memory", "Memoria", "RAM usata", HUD, 1, false, 120, 60, 72);
    private static final Module CROSS = new Module("crosshair", "Mirino", "Personalizzato", FEATURE, 2, false, 0, 0, 0);
    private static final Module ZOOM = new Module("zoom", "Zoom", "Tieni premuto C", FEATURE, 2, true, 0, 0, 0);
    private static final Module SPRINT = new Module("togglesprint", "ToggleSprint", "Ctrl sinistro", FEATURE, 2, false, 0, 0, 0);
    private static final Module BRIGHT = new Module("fullbright", "Fullbright", "Luce al massimo", FEATURE, 3, false, 0, 0, 0);
    private static final Module OUTLINE = new Module("outline", "Contorno blocco", "Colore e spessore", FEATURE, 3, false, 0, 0, 0);
    // Elementi disegnati da Minecraft: con i valori predefiniti sono identici all'originale.
    private static final Module HIT = new Module("hitcolor", "Colore colpo", "Tinta quando colpisci", FEATURE, 2, false, 0, 0, 0);
    private static final Module SNEAK = new Module("togglesneak", "ToggleSneak", "Shift sinistro", FEATURE, 2, false, 0, 0, 0);
    private static final Module WATCH = new Module("stopwatch", "Cronometro", "F8 avvia e azzera", HUD, 4, false, 120, 86, 72);
    private static final Module DATE = new Module("date", "Data", "Giorno e mese", HUD, 4, false, 120, 112, 72);
    private static final Module SAVER = new Module("saver", "Risparmio background", "15 FPS se non in primo piano", FEATURE, 4, true, 0, 0, 0);
    private static final Module CHAT = new Module("chat", "Chat", "Sfondo dei messaggi", GAME, 5, true, 4, 0, 50);
    private static final Module SIDEBAR = new Module("sidebar", "Classifica a destra", "Sfondo scoreboard", GAME, 5, true, 0, 0, 31);
    private static final Module TABLIST = new Module("tablist", "Lista giocatori", "Sfondo del tasto Tab", GAME, 5, true, 0, 0, 50);
    private static final Module[] ALL = {KEYS, CPS, FPS, CLOCK, SESSION, MEMORY, CROSS, ZOOM, SPRINT, BRIGHT, OUTLINE, HIT, SNEAK, WATCH, DATE, SAVER, CHAT, SIDEBAR, TABLIST};

    private static final int[] PALETTE = {0x000000, 0x0B0B0E, 0x3F3F46, 0xF4F4F5, 0x00E5FF, 0x4ADE80, 0xF87171, 0xFACC15, 0x60A5FA, 0xC084FC};
    private static final float[][] COLORS = {{1, 1, 1}, {0, 0.9f, 1}, {0.3f, 1, 0.4f}, {1, 0.3f, 0.3f}, {1, 0.85f, 0.2f}, {0.75f, 0.5f, 1}};
    private static final int ACCENT = 0x00C2E0, WHITE = 0xF4F4F5, MUTED = 0x8B8B94;
    private static int hitColor = 1, crossStyle, scroll;
    private static long watchStart, lastToggle;
    private static boolean sneaking, watchWas;
    private static float zoomNow = 1, restX, restY;
    // Buffer riusati: allocarne a ogni disegno costa memoria e microscatti.
    private static final FloatBuffer CURRENT = BufferUtils.createFloatBuffer(16), MODEL = BufferUtils.createFloatBuffer(16), PROJ = BufferUtils.createFloatBuffer(16);
    private static final SimpleDateFormat CLOCK_FORMAT = new SimpleDateFormat("HH:mm"), DATE_FORMAT = new SimpleDateFormat("dd/MM/yyyy");
    private static int color = 1, outlineWidth = 3, zoom = 4, cross = 6, scale = 100, gridStep = 8;
    private static boolean gridOn = true, guidesOn = true;

    private static final long START = System.currentTimeMillis();
    private static final ArrayDeque<Long> left = new ArrayDeque<>(), right = new ArrayDeque<>();
    private static final float[] press = new float[7];
    private static boolean open, edit, shiftWas, leftWas, rightWas, grabbedBefore, sprinting, drawing, own, loaded, dead, inWorld;
    private static Module dragging, selected, inspected;
    private static int dragX, dragY, frames, fps, font = -1, tab, inspectX, inspectY, slider = -1;
    private static float guideX = -1, guideY = -1;
    private static long second = System.currentTimeMillis();

    // Ultimo array di vertici: serve a riconoscere i rettangoli di chat, classifica e lista.
    private static ByteBuffer vertices;
    private static int vertexStart, vertexStride, vertexType, vertexSize;
    private static final Map<Module, float[]> seen = new HashMap<>(), current = new HashMap<>();

    // ---------------------------------------------------------------- agganci

    public static boolean blocked() {
        return (open || edit) && !own;
    }

    public static float fov(float value) {
        inWorld = true;
        return value / zoomNow;
    }

    /** Sensibilità ridotta mentre si usa lo zoom, senza perdere i decimali. */
    public static int mouseX(int delta) {
        if (zoomNow <= 1.01f) return delta;
        restX += delta / zoomNow;
        int out = (int) restX;
        restX -= out;
        return out;
    }

    public static int mouseY(int delta) {
        if (zoomNow <= 1.01f) return delta;
        restY += delta / zoomNow;
        int out = (int) restY;
        restY -= out;
        return out;
    }

    /** Minecraft tinge le entità colpite con (1, 0, 0, 0.3). */
    public static void texEnv(int target, int name, FloatBuffer values) {
        if (dead || drawing || !HIT.on || target != GL11.GL_TEXTURE_ENV || name != GL11.GL_TEXTURE_ENV_COLOR || values == null) return;
        int at = values.position();
        if (values.remaining() < 4 || values.get(at) != 1 || values.get(at + 1) != 0 || values.get(at + 2) != 0
                || Math.abs(values.get(at + 3) - 0.3f) > 0.001f) return;
        float[] rgb = COLORS[hitColor];
        values.put(at, rgb[0]).put(at + 1, rgb[1]).put(at + 2, rgb[2]).put(at + 3, 0.45f);
    }

    public static float lineWidth(float width) {
        if (dead || drawing || !OUTLINE.on || width != 2.0f) return width;
        FloatBuffer c = CURRENT;
        GL11.glGetFloat(GL11.GL_CURRENT_COLOR, c);
        if (c.get(0) != 0 || c.get(1) != 0 || c.get(2) != 0 || Math.abs(c.get(3) - 0.4f) > 0.01f) return width;
        float[] rgb = COLORS[color];
        GL11.glColor4f(rgb[0], rgb[1], rgb[2], 1);
        return outlineWidth;
    }

    public static void lightmap(int level, int x, int y, int w, int h, IntBuffer pixels) {
        if (dead || !BRIGHT.on || level != 0 || x != 0 || y != 0 || w != 16 || h != 16 || pixels == null) return;
        if (GL11.glGetTexLevelParameteri(GL11.GL_TEXTURE_2D, 0, GL11.GL_TEXTURE_WIDTH) != 16) return;
        for (int i = pixels.position(), end = Math.min(pixels.limit(), i + 256); i < end; i++) pixels.put(i, -1);
    }

    public static boolean keyState(boolean state) {
        if (dead || own || !Mouse.isGrabbed()) return state;
        int key = Keyboard.getEventKey();
        // Il gioco legge lo stesso evento più volte: l'interruttore deve scattare una volta sola.
        boolean press = state && !Keyboard.isRepeatEvent() && Keyboard.getEventNanoseconds() != lastToggle;
        if (press && (key == Keyboard.KEY_LCONTROL || key == Keyboard.KEY_LSHIFT)) lastToggle = Keyboard.getEventNanoseconds();
        if (SPRINT.on && key == Keyboard.KEY_LCONTROL) {
            if (press) sprinting = !sprinting;
            return sprinting;
        }
        if (SNEAK.on && key == Keyboard.KEY_LSHIFT) {
            if (press) sneaking = !sneaking;
            return sneaking;
        }
        return state;
    }

    public static void vertexPointer(int size, int type, int stride, ByteBuffer buffer) {
        vertices = buffer;
        vertexStart = buffer == null ? 0 : buffer.position();
        vertexSize = size;
        vertexType = type;
        vertexStride = stride == 0 ? size * 4 : stride;
    }

    /** true = il disegno originale va saltato perché l'abbiamo sostituito (o rimosso). */
    public static boolean drawArrays(int mode, int first, int count) {
        if (dead || drawing || !inWorld || mode != GL11.GL_QUADS || count != 4 || vertices == null) return false;
        try {
            return gameRect(first);
        } catch (Throwable t) {
            vertices = null;
            return false;
        }
    }

    private static boolean gameRect(int first) {
        if (vertexType != GL11.GL_FLOAT || vertexSize < 2 || GL11.glIsEnabled(GL11.GL_TEXTURE_2D)
                || GL11.glIsEnabled(GL11.GL_COLOR_ARRAY)) return false;
        FloatBuffer c = CURRENT, m = MODEL, p = PROJ;
        GL11.glGetFloat(GL11.GL_CURRENT_COLOR, c);
        float r = c.get(0), g = c.get(1), b = c.get(2), a = c.get(3);
        boolean black = r == 0 && g == 0 && b == 0;
        boolean row = r == 1 && g == 1 && b == 1 && Math.abs(a - 32 / 255f) < 0.01f;
        if (!row && !(black && a > 0.01f && a < 0.52f)) return false;
        GL11.glGetFloat(GL11.GL_PROJECTION_MATRIX, p);
        // Solo la proiezione ortografica dell'interfaccia.
        if (p.get(15) != 1 || p.get(0) <= 0) return false;
        GL11.glGetFloat(GL11.GL_MODELVIEW_MATRIX, m);
        int screenW = Display.getWidth(), screenH = Display.getHeight();
        float toPixels = screenW / (2 / p.get(0));
        float[] local = new float[8];
        float x0 = Float.MAX_VALUE, y0 = Float.MAX_VALUE, x1 = -Float.MAX_VALUE, y1 = -Float.MAX_VALUE;
        for (int i = 0; i < 4; i++) {
            int at = vertexStart + (first + i) * vertexStride;
            float x = vertices.getFloat(at), y = vertices.getFloat(at + 4);
            local[i * 2] = x;
            local[i * 2 + 1] = y;
            float px = (m.get(0) * x + m.get(12)) * toPixels, py = (m.get(5) * y + m.get(13)) * toPixels;
            x0 = Math.min(x0, px);
            x1 = Math.max(x1, px);
            y0 = Math.min(y0, py);
            y1 = Math.max(y1, py);
        }
        Module target = null;
        float base = 1;
        boolean centered = Math.abs((x0 + x1) / 2 - screenW / 2f) < 4 * toPixels;
        if (row) {
            float[] box = current.get(TABLIST);
            if (box != null && x0 >= box[0] - 2 && x1 <= box[2] + 2) target = TABLIST;
            base = 32 / 255f;
        } else if (x1 > screenW * 0.93f && y0 > screenH * 0.1f && (Math.abs(a - 80 / 255f) < 0.02f || Math.abs(a - 96 / 255f) < 0.02f)) {
            target = SIDEBAR;
            base = 80 / 255f;
        } else if (x0 < screenW * 0.03f && y0 > screenH * 0.3f && x1 < screenW * 0.7f && y1 - y0 < screenH * 0.08f) {
            target = CHAT;
            base = 127 / 255f;
        } else if (centered && y0 < screenH * 0.5f && Math.abs(a - 128 / 255f) < 0.01f) {
            target = TABLIST;
            base = 128 / 255f;
        }
        if (target == null) return false;
        float[] box = current.get(target);
        if (box == null) current.put(target, new float[] {x0, y0, x1, y1});
        else {
            box[0] = Math.min(box[0], x0);
            box[1] = Math.min(box[1], y0);
            box[2] = Math.max(box[2], x1);
            box[3] = Math.max(box[3], y1);
        }
        if (!target.on) return false;
        if (!target.bgOn || target.bgAlpha == 0) return true;
        // Le proporzioni originali (titolo, dissolvenza della chat) restano.
        float alpha = Math.min(1, target.bgAlpha / 100f * (a / base) * (row ? 0.25f : 1));
        if (row) color(0xFFFFFF, alpha);
        else color(target.bgColor, alpha);
        GL11.glBegin(GL11.GL_QUADS);
        for (int i = 0; i < 4; i++) GL11.glVertex2f(local[i * 2], local[i * 2 + 1]);
        GL11.glEnd();
        GL11.glColor4f(r, g, b, a);
        return true;
    }

    public static void frame() {
        if (dead || !Display.isCreated() || !Keyboard.isCreated() || !Mouse.isCreated()) return;
        try {
            if (!loaded) load();
            drawing = true;
            if (font < 0) createFont();
            for (Module m : ALL) measure(m);
            drawing = false;
            update();
            draw();
            seen.putAll(current);
            current.clear();
            inWorld = false;
            // Fuori primo piano il gioco non ha bisogno di centinaia di FPS.
            if (SAVER.on && !Display.isActive()) Thread.sleep(60);
        } catch (Throwable t) {
            dead = true;
            open = edit = false;
            System.out.println("[Onyx] overlay disattivato: " + t);
        }
    }

    // ---------------------------------------------------------------- geometria

    private static float ui() {
        return Math.max(0.5f, Math.min(2f, Math.min(Display.getWidth() / 660f, Display.getHeight() / 440f)));
    }
    /** Pixel per unità HUD. */
    private static float factor() { return scale / 100f * Math.max(1f, Display.getHeight() / 600f); }
    private static float hudW() { return Display.getWidth() / factor(); }
    private static float hudH() { return Display.getHeight() / factor(); }
    private static int clamp(int v, int min, int max) { return Math.max(min, Math.min(v, Math.max(min, max))); }
    private static boolean inside(float px, float py, float x, float y, float w, float h) {
        return px >= x && px < x + w && py >= y && py < y + h;
    }

    private static String value(Module m) {
        if (m == FPS) return "FPS " + fps;
        if (m == CPS) return "CPS " + left.size() + " | " + right.size();
        if (m == CLOCK) return CLOCK_FORMAT.format(new Date());
        if (m == DATE) return DATE_FORMAT.format(new Date());
        if (m == WATCH) {
            long t = watchStart == 0 ? 0 : System.currentTimeMillis() - watchStart;
            return String.format("%02d:%02d.%d", t / 60000, t / 1000 % 60, t / 100 % 10);
        }
        if (m == SESSION) {
            long s = (System.currentTimeMillis() - START) / 1000;
            return String.format("%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60);
        }
        Runtime rt = Runtime.getRuntime();
        return "RAM " + (rt.totalMemory() - rt.freeMemory()) / 1048576 + " MB";
    }

    /** Dimensioni reali in unità HUD, calcolate prima di ogni hit-test. */
    private static void measure(Module m) {
        if (m.kind == HUD) {
            int w = m == KEYS ? 92 : (int) width(value(m), 13) + 16, h = m == KEYS ? 122 : 22;
            m.w = Math.round(w * m.modScale / 100f);
            m.h = Math.round(h * m.modScale / 100f);
        } else if (m.kind == GAME) {
            float[] box = seen.get(m);
            float f = factor();
            if (box != null) {
                m.x = (int) (box[0] / f);
                m.y = (int) (box[1] / f);
                m.w = Math.max(20, (int) ((box[2] - box[0]) / f));
                m.h = Math.max(12, (int) ((box[3] - box[1]) / f));
            } else {
                m.w = 120;
                m.h = m == CHAT ? 36 : 80;
                m.x = m == CHAT ? 4 : m == SIDEBAR ? (int) hudW() - m.w - 2 : (int) (hudW() - m.w) / 2;
                m.y = m == CHAT ? (int) hudH() - 90 : m == SIDEBAR ? (int) (hudH() - m.h) / 2 : 40;
            }
        }
    }

    // ---------------------------------------------------------------- input

    private static void update() {
        long now = System.currentTimeMillis();
        frames++;
        if (now - second >= 1000) {
            fps = (int) (frames * 1000 / (now - second));
            frames = 0;
            second = now;
        }
        boolean l = Mouse.isButtonDown(0), r = Mouse.isButtonDown(1);
        if (l && !leftWas && !open && !edit) left.add(now);
        if (r && !rightWas && !open && !edit) right.add(now);
        leftWas = l;
        rightWas = r;
        while (!left.isEmpty() && now - left.peek() > 1000) left.poll();
        while (!right.isEmpty() && now - right.peek() > 1000) right.poll();

        boolean zooming = ZOOM.on && !open && !edit && Mouse.isGrabbed() && Keyboard.isKeyDown(Keyboard.KEY_C);
        zoomNow += ((zooming ? zoom : 1) - zoomNow) * 0.35f;
        if (!zooming && zoomNow < 1.02f) zoomNow = 1;
        boolean watchKey = WATCH.on && Mouse.isGrabbed() && Keyboard.isKeyDown(Keyboard.KEY_F8);
        if (watchKey && !watchWas) watchStart = watchStart == 0 ? now : 0;
        watchWas = watchKey;

        boolean shift = Keyboard.isKeyDown(Keyboard.KEY_RSHIFT);
        // Nell'editor Shift serve per il micro-spostamento.
        if (shift && !shiftWas && !edit && (open || Mouse.isGrabbed())) toggle();
        shiftWas = shift;
        if (!open && !edit) return;
        own = true;
        try {
            while (Keyboard.next()) {
                if (Keyboard.getEventKeyState()) key(Keyboard.getEventKey());
            }
            while (Mouse.next()) {
                int button = Mouse.getEventButton();
                int wheel = Mouse.getEventDWheel();
                if (open && wheel != 0 && tab != GENERAL) scroll = clamp(scroll + (wheel < 0 ? 1 : -1), 0, maxScroll());
                if ((open || edit) && button >= 0 && button <= 1 && Mouse.getEventButtonState()) {
                    click(Mouse.getEventX(), Display.getHeight() - Mouse.getEventY(), button);
                }
            }
            float mx = Mouse.getX(), my = Display.getHeight() - Mouse.getY();
            if (!Mouse.isButtonDown(0)) {
                if (dragging != null || slider >= 0) save();
                dragging = null;
                slider = -1;
                guideX = guideY = -1;
            } else if (slider >= 0 && inspected != null) {
                setSlider(mx / ui());
            } else if (dragging != null) {
                drag(mx / factor() - dragX, my / factor() - dragY);
            }
        } finally {
            own = false;
        }
    }

    private static void key(int code) {
        if (code == Keyboard.KEY_ESCAPE) {
            if (inspected != null) inspected = null;
            else if (edit) {
                edit = false;
                open = true;
                selected = null;
                save();
            } else toggle();
            return;
        }
        if (!edit || selected == null || selected.kind != HUD) return;
        int step = Keyboard.isKeyDown(Keyboard.KEY_LSHIFT) || Keyboard.isKeyDown(Keyboard.KEY_RSHIFT) ? 1 : gridStep;
        int x = selected.x, y = selected.y;
        if (code == Keyboard.KEY_LEFT) x -= step;
        else if (code == Keyboard.KEY_RIGHT) x += step;
        else if (code == Keyboard.KEY_UP) y -= step;
        else if (code == Keyboard.KEY_DOWN) y += step;
        else return;
        place(selected, x, y);
        save();
    }

    private static void place(Module m, int x, int y) {
        m.x = clamp(x, 0, (int) hudW() - m.w);
        m.y = clamp(y, 0, (int) hudH() - m.h);
    }

    private static void drag(float rawX, float rawY) {
        Module m = dragging;
        float x = gridOn ? Math.round(rawX / gridStep) * gridStep : rawX;
        float y = gridOn ? Math.round(rawY / gridStep) * gridStep : rawY;
        guideX = guideY = -1;
        if (guidesOn) {
            List<Float> xs = new ArrayList<>(), ys = new ArrayList<>();
            for (Module o : ALL) {
                if (o == m || o.kind != HUD || !o.on) continue;
                xs.add((float) o.x);
                xs.add((float) (o.x + o.w));
                ys.add((float) o.y);
                ys.add((float) (o.y + o.h));
            }
            float best = SNAP_TOLERANCE + 1;
            float cx = hudW() / 2, cy = hudH() / 2;
            if (Math.abs(rawX + m.w / 2f - cx) < best) { best = Math.abs(rawX + m.w / 2f - cx); x = cx - m.w / 2f; guideX = cx; }
            for (float line : xs) {
                if (Math.abs(rawX - line) < best) { best = Math.abs(rawX - line); x = line; guideX = line; }
                if (Math.abs(rawX + m.w - line) < best) { best = Math.abs(rawX + m.w - line); x = line - m.w; guideX = line; }
            }
            best = SNAP_TOLERANCE + 1;
            if (Math.abs(rawY + m.h / 2f - cy) < best) { best = Math.abs(rawY + m.h / 2f - cy); y = cy - m.h / 2f; guideY = cy; }
            for (float line : ys) {
                if (Math.abs(rawY - line) < best) { best = Math.abs(rawY - line); y = line; guideY = line; }
                if (Math.abs(rawY + m.h - line) < best) { best = Math.abs(rawY + m.h - line); y = line - m.h; guideY = line; }
            }
        }
        place(m, Math.round(x), Math.round(y));
    }

    private static void toggle() {
        open = !open;
        dragging = null;
        inspected = null;
        if (open) {
            grabbedBefore = Mouse.isGrabbed();
            Mouse.setGrabbed(false);
        } else {
            save();
            Mouse.setGrabbed(grabbedBefore);
            own = true;
            Mouse.getDX();
            Mouse.getDY();
            own = false;
        }
    }

    private static final int PANEL_W = 600, PANEL_H = 392, ROWS = 6, GENERAL = 6, CARD_W = 218, CARD_H = 40, INSPECT_W = 214;
    private static final String[] TABS = {"Tutti", "HUD", "PvP", "Visuale", "QoL", "Gioco", "Generale"};
    private static final String[] BAR = {"Menu", "Griglia", "Passo", "Guide", "Reset posizioni"};
    private static final int[] BAR_W = {70, 92, 74, 84, 118};

    private static float panelX() { return (int) ((Display.getWidth() / ui() - PANEL_W) / 2); }
    private static float panelY() { return (int) ((Display.getHeight() / ui() - PANEL_H) / 2); }

    private static List<Module> visible() {
        List<Module> list = new ArrayList<>();
        for (Module m : ALL) if (tab == 0 || m.category == tab) list.add(m);
        return list;
    }

    private static int maxScroll() {
        return Math.max(0, (visible().size() + 1) / 2 - ROWS);
    }

    /** Solo le card della pagina corrente. */
    private static List<Module> page() {
        List<Module> list = visible();
        int from = Math.min(scroll, maxScroll()) * 2;
        return list.subList(from, Math.min(list.size(), from + ROWS * 2));
    }

    private static void inspect(Module m, float px, float py) {
        inspected = m;
        inspectX = clamp((int) px + 6, 4, (int) (Display.getWidth() / ui()) - INSPECT_W - 4);
        inspectY = clamp((int) py, 4, (int) (Display.getHeight() / ui()) - inspectorHeight() - 4);
    }

    private static int inspectorHeight() {
        return inspected.kind == GAME ? 154 : inspected.kind == FEATURE ? 92 : 310;
    }

    private static void click(float mx, float my, int button) {
        float px = mx / ui(), py = my / ui();
        if (inspected != null) {
            if (inside(px, py, inspectX, inspectY, INSPECT_W, inspectorHeight())) {
                if (button == 0) inspectorClick(px - inspectX, py - inspectY);
                return;
            }
            inspected = null;
        }
        if (edit) {
            editorClick(mx, my, button);
            return;
        }
        float x = panelX(), y = panelY();
        if (!inside(px, py, x, y, PANEL_W, PANEL_H)) return;
        if (inside(px, py, x + PANEL_W - 156, y + 12, 112, 26)) {
            open = false;
            edit = true;
            return;
        }
        if (inside(px, py, x + PANEL_W - 36, y + 12, 26, 26)) {
            toggle();
            return;
        }
        for (int i = 0; i < TABS.length; i++) {
            if (inside(px, py, x + 10, y + 58 + i * 32, 118, 28)) {
                tab = i;
                scroll = 0;
            }
        }
        if (tab == GENERAL) {
            for (int i = 0; i < 7; i++) {
                float row = y + 58 + i * 42;
                if (inside(px, py, x + 470, row + 8, 24, 24)) general(i, -1);
                if (inside(px, py, x + 558, row + 8, 24, 24)) general(i, 1);
            }
        } else {
            List<Module> list = page();
            for (int i = 0; i < list.size(); i++) {
                Module m = list.get(i);
                if (!inside(px, py, x + 138 + (i % 2) * (CARD_W + 8), y + 58 + (i / 2) * 44, CARD_W, CARD_H)) continue;
                if (button == 1) inspect(m, px, py);
                else {
                    m.on = !m.on;
                    if (m == SPRINT) sprinting = false;
                    if (m == SNEAK) sneaking = false;
                }
            }
        }
        save();
    }

    private static void editorClick(float mx, float my, int button) {
        float px = mx / ui(), py = my / ui();
        float bx = barX();
        if (inside(px, py, bx, 8, barWidth(), 30)) {
            float at = bx + 4;
            for (int i = 0; i < BAR.length; i++) {
                if (inside(px, py, at, 12, BAR_W[i], 22) && button == 0) {
                    if (i == 0) { edit = false; open = true; selected = null; }
                    else if (i == 1) gridOn = !gridOn;
                    else if (i == 2) gridStep = gridStep == 4 ? 8 : gridStep == 8 ? 16 : 4;
                    else if (i == 3) guidesOn = !guidesOn;
                    else for (Module m : ALL) if (m.kind == HUD) { m.x = m.dx; m.y = m.dy; }
                    save();
                }
                at += BAR_W[i] + 4;
            }
            return;
        }
        float hx = mx / factor(), hy = my / factor();
        selected = null;
        for (Module m : ALL) {
            if (m.kind == FEATURE || (m.kind == HUD && !m.on) || !inside(hx, hy, m.x, m.y, m.w, m.h)) continue;
            selected = m;
            // I moduli dell'HUD stanno sopra agli elementi di gioco.
            if (m.kind == HUD) break;
        }
        if (selected == null) return;
        if (button == 1) inspect(selected, px, py);
        else if (selected.kind == HUD) {
            dragging = selected;
            dragX = (int) hx - selected.x;
            dragY = (int) hy - selected.y;
        }
    }

    private static void general(int setting, int step) {
        switch (setting) {
            case 0: scale = clamp(scale + 10 * step, 60, 200); break;
            case 1: zoom = clamp(zoom + step, 2, 10); break;
            case 2: cross = clamp(cross + step, 2, 20); break;
            case 3: outlineWidth = clamp(outlineWidth + step, 1, 8); break;
            case 4: color = (color + step + COLORS.length) % COLORS.length; break;
            case 5: hitColor = (hitColor + step + COLORS.length) % COLORS.length; break;
            default: crossStyle = (crossStyle + step + 4) % 4; break;
        }
    }

    // ---------------------------------------------------------------- ispettore

    private static final String[] SLIDERS = {"Opacità sfondo", "Angoli", "Bordo", "Scala"};
    private static final int[][] RANGE = {{0, 100}, {0, 16}, {0, 3}, {60, 150}};

    private static int read(Module m, int i) {
        return i == 0 ? m.bgAlpha : i == 1 ? m.cornerRadius : i == 2 ? m.borderWidth : m.modScale;
    }

    private static void write(Module m, int i, int v) {
        v = clamp(v, RANGE[i][0], RANGE[i][1]);
        if (i == 0) m.bgAlpha = v;
        else if (i == 1) m.cornerRadius = v;
        else if (i == 2) m.borderWidth = v;
        else m.modScale = v;
    }

    private static void setSlider(float px) {
        float t = (px - inspectX - 12) / (INSPECT_W - 24f);
        write(inspected, slider, Math.round(RANGE[slider][0] + Math.max(0, Math.min(1, t)) * (RANGE[slider][1] - RANGE[slider][0])));
        measure(inspected);
    }

    private static void inspectorClick(float x, float y) {
        Module m = inspected;
        if (m.kind == FEATURE) {
            if (y >= 32 && y < 58) m.on = !m.on;
            else if (y >= 62) { m.on = m.defaultOn; m.resetStyle(); }
            save();
            return;
        }
        if (y >= 30 && y < 52) m.bgOn = !m.bgOn;
        int sliders = m.kind == GAME ? 1 : 4;
        for (int i = 0; i < sliders; i++) {
            if (y >= 54 + i * 30 && y < 82 + i * 30) {
                slider = i;
                setSlider(inspectX + x);
            }
        }
        int colors = m.kind == GAME ? 1 : 3, start = 54 + sliders * 30;
        for (int i = 0; i < colors; i++) {
            float top = start + i * 34 + 14;
            for (int j = 0; j < PALETTE.length; j++) {
                if (!inside(x, y, 12 + j * 19, top, 17, 17)) continue;
                if (i == 0) m.bgColor = PALETTE[j];
                else if (i == 1) m.textColor = PALETTE[j];
                else m.accentColor = PALETTE[j];
            }
        }
        if (y >= inspectorHeight() - 30) m.resetStyle();
        measure(m);
        save();
    }

    private static void inspector() {
        Module m = inspected;
        int x = inspectX, y = inspectY, h = inspectorHeight();
        round(x - 1, y - 1, INSPECT_W + 2, h + 2, 10, 0x3A3A44, 1);
        round(x, y, INSPECT_W, h, 9, 0x111115, 0.98f);
        text(m.name, x + 12, y + 7, 14, WHITE);
        if (m.kind == FEATURE) {
            text("Attivo", x + 12, y + 36, 12, MUTED);
            pill(x + INSPECT_W - 42, y + 36, m.on);
            button(x + 10, y + 62, INSPECT_W - 20, 22, "Ripristina", false);
            return;
        }
        text("Sfondo", x + 12, y + 33, 12, MUTED);
        pill(x + INSPECT_W - 42, y + 32, m.bgOn);
        int sliders = m.kind == GAME ? 1 : 4;
        for (int i = 0; i < sliders; i++) {
            int top = y + 54 + i * 30;
            String v = read(m, i) + (i == 0 || i == 3 ? "%" : " px");
            text(SLIDERS[i], x + 12, top, 11, MUTED);
            text(v, x + INSPECT_W - 12 - width(v, 11), top, 11, WHITE);
            float t = (read(m, i) - RANGE[i][0]) / (float) (RANGE[i][1] - RANGE[i][0]);
            round(x + 12, top + 18, INSPECT_W - 24, 4, 2, 0x2C2C34, 1);
            round(x + 12, top + 18, (INSPECT_W - 24) * t, 4, 2, ACCENT, 1);
            round(x + 12 + (INSPECT_W - 24) * t - 5, top + 15, 10, 10, 5, WHITE, 1);
        }
        String[] names = {"Colore sfondo", "Colore testo", "Colore bordo e tasti"};
        int[] current = {m.bgColor, m.textColor, m.accentColor};
        int start = y + 54 + sliders * 30;
        for (int i = 0; i < (m.kind == GAME ? 1 : 3); i++) {
            text(names[i], x + 12, start + i * 34, 11, MUTED);
            for (int j = 0; j < PALETTE.length; j++) {
                int sx = x + 12 + j * 19, sy = start + i * 34 + 14;
                if (current[i] == PALETTE[j]) round(sx - 2, sy - 2, 21, 21, 6, ACCENT, 1);
                round(sx, sy, 17, 17, 5, 0x55555F, 1);
                round(sx + 1, sy + 1, 15, 15, 4, PALETTE[j], 1);
            }
        }
        button(x + 10, y + h - 28, INSPECT_W - 20, 22, "Reset stile", false);
    }

    // ---------------------------------------------------------------- disegno

    private static void draw() {
        int width = Display.getWidth(), height = Display.getHeight();
        int program = GLContext.getCapabilities().OpenGL20 ? GL11.glGetInteger(GL20.GL_CURRENT_PROGRAM) : 0;
        drawing = true;
        GL11.glPushAttrib(GL11.GL_ALL_ATTRIB_BITS);
        try {
            if (program != 0) GL20.glUseProgram(0);
            if (GLContext.getCapabilities().OpenGL13) {
                GL13.glActiveTexture(GL13.GL_TEXTURE1);
                GL11.glDisable(GL11.GL_TEXTURE_2D);
                GL13.glActiveTexture(GL13.GL_TEXTURE0);
            }
            GL11.glMatrixMode(GL11.GL_TEXTURE);
            GL11.glPushMatrix();
            GL11.glLoadIdentity();
            GL11.glMatrixMode(GL11.GL_PROJECTION);
            GL11.glPushMatrix();
            GL11.glLoadIdentity();
            GL11.glOrtho(0, width, height, 0, -1, 1);
            GL11.glMatrixMode(GL11.GL_MODELVIEW);
            GL11.glPushMatrix();
            GL11.glLoadIdentity();
            GL11.glViewport(0, 0, width, height);
            for (int cap : new int[] {GL11.GL_DEPTH_TEST, GL11.GL_CULL_FACE, GL11.GL_LIGHTING, GL11.GL_ALPHA_TEST, GL11.GL_FOG,
                    GL11.GL_SCISSOR_TEST, GL11.GL_STENCIL_TEST, GL11.GL_COLOR_LOGIC_OP, GL11.GL_TEXTURE_2D}) {
                GL11.glDisable(cap);
            }
            GL11.glColorMask(true, true, true, true);
            GL11.glTexEnvi(GL11.GL_TEXTURE_ENV, GL11.GL_TEXTURE_ENV_MODE, GL11.GL_MODULATE);
            GL11.glEnable(GL11.GL_BLEND);
            GL11.glBlendFunc(GL11.GL_SRC_ALPHA, GL11.GL_ONE_MINUS_SRC_ALPHA);
            if (edit) grid();
            if (open || edit || Mouse.isGrabbed()) {
                if (CROSS.on && !open && !edit) crosshair(width / 2, height / 2);
                GL11.glPushMatrix();
                GL11.glScalef(factor(), factor(), 1);
                for (Module m : ALL) if (m.kind == HUD && m.on) hud(m);
                if (edit) outlines();
                GL11.glPopMatrix();
            }
            if (open) rect(0, 0, width, height, 0, 0, 0, 0.45f);
            if (open || edit) {
                GL11.glPushMatrix();
                GL11.glScalef(ui(), ui(), 1);
                if (open) menu();
                else bar();
                if (inspected != null) inspector();
                GL11.glPopMatrix();
            }
            GL11.glMatrixMode(GL11.GL_TEXTURE);
            GL11.glPopMatrix();
            GL11.glMatrixMode(GL11.GL_PROJECTION);
            GL11.glPopMatrix();
            GL11.glMatrixMode(GL11.GL_MODELVIEW);
            GL11.glPopMatrix();
        } finally {
            GL11.glPopAttrib();
            if (program != 0) GL20.glUseProgram(program);
            drawing = false;
        }
    }

    private static void color(int rgb, float alpha) {
        GL11.glColor4f((rgb >> 16 & 255) / 255f, (rgb >> 8 & 255) / 255f, (rgb & 255) / 255f, alpha);
    }

    private static void rect(float x, float y, float w, float h, float r, float g, float b, float a) {
        GL11.glColor4f(r, g, b, a);
        GL11.glBegin(GL11.GL_QUADS);
        GL11.glVertex2f(x, y);
        GL11.glVertex2f(x, y + h);
        GL11.glVertex2f(x + w, y + h);
        GL11.glVertex2f(x + w, y);
        GL11.glEnd();
    }

    private static final float[] COS = new float[24], SIN = new float[24];
    static {
        for (int i = 0; i < 24; i++) {
            COS[i] = (float) Math.cos(Math.toRadians(i * 15));
            SIN[i] = (float) Math.sin(Math.toRadians(i * 15));
        }
    }

    private static void path(float x, float y, float w, float h, float radius) {
        float r = Math.max(0, Math.min(radius, Math.min(w, h) / 2));
        float[][] corners = {{x + w - r, y + r, 270}, {x + w - r, y + h - r, 0}, {x + r, y + h - r, 90}, {x + r, y + r, 180}};
        for (float[] c : corners) {
            for (int a = (int) c[2] / 15, end = a + 6; a <= end; a++) {
                GL11.glVertex2f(c[0] + COS[a % 24] * r, c[1] + SIN[a % 24] * r);
            }
        }
    }

    private static void round(float x, float y, float w, float h, float radius, int rgb, float alpha) {
        if (w <= 0 || h <= 0 || alpha <= 0) return;
        color(rgb, alpha);
        GL11.glBegin(GL11.GL_POLYGON);
        path(x, y, w, h, radius);
        GL11.glEnd();
    }

    private static void border(float x, float y, float w, float h, float radius, float thickness, int rgb) {
        color(rgb, 1);
        GL11.glLineWidth(thickness);
        GL11.glBegin(GL11.GL_LINE_LOOP);
        path(x, y, w, h, radius);
        GL11.glEnd();
    }

    /** Sfondo e bordo secondo lo stile del modulo. */
    private static void panel(Module m, float x, float y, float w, float h, int background) {
        if (m.bgOn && m.bgAlpha > 0) round(x, y, w, h, m.cornerRadius, background, m.bgAlpha / 100f);
        if (m.borderWidth > 0) border(x, y, w, h, m.cornerRadius, m.borderWidth, m.accentColor);
    }

    private static void box(Module m, String s) {
        float w = width(s, 13) + 16;
        panel(m, 0, 0, w, 22, m.bgColor);
        text(s, 8, 2, 13, m.textColor);
    }

    private static void key(Module m, int index, boolean down, String label, float x, float y, float w) {
        press[index] += ((down ? 1 : 0) - press[index]) * 0.35f;
        panel(m, x, y, w, 28, m.bgColor);
        round(x, y, w, 28, m.cornerRadius, m.accentColor, press[index] * 0.85f);
        center(label, x + w / 2, y + 5, 13, press[index] > 0.5f ? 0x09090B : m.textColor);
    }

    private static void hud(Module m) {
        GL11.glPushMatrix();
        GL11.glTranslatef(m.x, m.y, 0);
        GL11.glScalef(m.modScale / 100f, m.modScale / 100f, 1);
        if (m == KEYS) {
            key(m, 0, Keyboard.isKeyDown(Keyboard.KEY_W), "W", 31, 0, 30);
            key(m, 1, Keyboard.isKeyDown(Keyboard.KEY_A), "A", 0, 31, 30);
            key(m, 2, Keyboard.isKeyDown(Keyboard.KEY_S), "S", 31, 31, 30);
            key(m, 3, Keyboard.isKeyDown(Keyboard.KEY_D), "D", 62, 31, 30);
            key(m, 4, Mouse.isButtonDown(0), "LMB", 0, 62, 45);
            key(m, 5, Mouse.isButtonDown(1), "RMB", 47, 62, 45);
            key(m, 6, Keyboard.isKeyDown(Keyboard.KEY_SPACE), "---", 0, 93, 92);
        } else {
            box(m, value(m));
        }
        GL11.glPopMatrix();
    }

    private static void crosshair(int cx, int cy) {
        float[] c = COLORS[color];
        if (crossStyle == 2) {
            round(cx - cross / 2f, cy - cross / 2f, cross, cross, cross / 2f, rgb(c), 1);
        } else if (crossStyle == 3) {
            border(cx - cross, cy - cross, cross * 2, cross * 2, cross, 2, rgb(c));
        } else {
            float gap = crossStyle == 1 ? 3 : 0;
            rect(cx - gap - cross, cy - 1, cross, 2, c[0], c[1], c[2], 1);
            rect(cx + gap, cy - 1, cross, 2, c[0], c[1], c[2], 1);
            rect(cx - 1, cy - gap - cross, 2, cross, c[0], c[1], c[2], 1);
            rect(cx - 1, cy + gap, 2, cross, c[0], c[1], c[2], 1);
        }
    }

    private static int rgb(float[] c) {
        return (int) (c[0] * 255) << 16 | (int) (c[1] * 255) << 8 | (int) (c[2] * 255);
    }

    private static void grid() {
        if (!gridOn) return;
        float f = factor();
        for (int i = 0; i * gridStep * f < Display.getWidth(); i++) {
            rect((int) (i * gridStep * f), 0, 1, Display.getHeight(), 1, 1, 1, i % 4 == 0 ? 0.16f : 0.06f);
        }
        for (int i = 0; i * gridStep * f < Display.getHeight(); i++) {
            rect(0, (int) (i * gridStep * f), Display.getWidth(), 1, 1, 1, 1, i % 4 == 0 ? 0.16f : 0.06f);
        }
    }

    private static void outlines() {
        for (Module m : ALL) {
            if (m.kind == GAME) {
                round(m.x, m.y, m.w, m.h, 3, 0xFFFFFF, 0.08f);
                border(m.x, m.y, m.w, m.h, 3, 1, m == selected ? ACCENT : 0x9A9AA5);
                text(m.name, m.x + 4, m.y + 2, 10, WHITE);
            } else if (m.kind == HUD && m.on) {
                border(m.x - 1, m.y - 1, m.w + 2, m.h + 2, 3, 1, m == selected ? ACCENT : 0x6B6B75);
            }
        }
        if (guideX >= 0) rect(guideX, 0, 1 / factor(), hudH(), 1, 0.3f, 0.6f, 1);
        if (guideY >= 0) rect(0, guideY, hudW(), 1 / factor(), 1, 0.3f, 0.6f, 1);
    }

    private static float barWidth() {
        float total = 4;
        for (int w : BAR_W) total += w + 4;
        return total;
    }

    private static float barX() { return (int) ((Display.getWidth() / ui() - barWidth()) / 2); }

    private static void button(float x, float y, float w, float h, String label, boolean accent) {
        boolean hover = inside(Mouse.getX() / ui(), (Display.getHeight() - Mouse.getY()) / ui(), x, y, w, h);
        round(x, y, w, h, 6, accent ? (hover ? 0x33D6F0 : ACCENT) : (hover ? 0x34343D : 0x222229), 1);
        center(label, x + w / 2, y + h / 2 - 9, 12, accent ? 0x061014 : WHITE);
    }

    private static void bar() {
        float x = barX();
        round(x, 8, barWidth(), 30, 9, 0x0E0E11, 0.94f);
        String[] labels = {"‹ " + BAR[0], BAR[1] + (gridOn ? ": ON" : ": OFF"), BAR[2] + ": " + gridStep, BAR[3] + (guidesOn ? ": ON" : ": OFF"), BAR[4]};
        float at = x + 4;
        for (int i = 0; i < BAR.length; i++) {
            button(at, 12, BAR_W[i], 22, labels[i], i == 0);
            at += BAR_W[i] + 4;
        }
        center("Trascina · frecce per spostare (Shift = 1 px) · click destro per lo stile · Esc per tornare",
                Display.getWidth() / ui() / 2, 42, 11, WHITE);
    }

    private static void pill(float x, float y, boolean on) {
        round(x, y, 30, 16, 8, on ? ACCENT : 0x2C2C34, 1);
        round(x + (on ? 16 : 2), y + 2, 12, 12, 6, on ? 0xFFFFFF : 0x8B8B94, 1);
    }

    private static void menu() {
        float x = panelX(), y = panelY();
        float mx = Mouse.getX() / ui(), my = (Display.getHeight() - Mouse.getY()) / ui();
        round(x - 1, y - 1, PANEL_W + 2, PANEL_H + 2, 13, 0x3A3A44, 0.9f);
        round(x, y, PANEL_W, PANEL_H, 12, 0x0E0E11, 0.95f);
        round(x + 16, y + 15, 20, 20, 5, ACCENT, 1);
        round(x + 22, y + 21, 8, 8, 2, 0x0E0E11, 1);
        text("ONYX", x + 44, y + 13, 19, WHITE);
        button(x + PANEL_W - 156, y + 12, 112, 26, "Modifica HUD", true);
        button(x + PANEL_W - 36, y + 12, 26, 26, "X", false);
        rect(x, y + 48, PANEL_W, 1, 0.16f, 0.16f, 0.2f, 1);
        for (int i = 0; i < TABS.length; i++) {
            float ty = y + 58 + i * 32;
            if (i == tab || inside(mx, my, x + 10, ty, 118, 28)) round(x + 10, ty, 118, 28, 7, i == tab ? 0x222229 : 0x17171C, 1);
            if (i == tab) round(x + 10, ty + 6, 3, 16, 1.5f, ACCENT, 1);
            text(TABS[i], x + 22, ty + 5, 13, i == tab ? WHITE : MUTED);
        }
        if (tab == GENERAL) {
            String[] names = {"Scala di tutto l'HUD", "Ingrandimento zoom", "Dimensione mirino", "Spessore contorno",
                    "Colore contorno e mirino", "Colore del colpo", "Forma mirino"};
            String[] values = {scale + "%", zoom + "x", String.valueOf(cross), String.valueOf(outlineWidth), "", "",
                    new String[] {"Croce", "Aperta", "Punto", "Cerchio"}[crossStyle]};
            for (int i = 0; i < 7; i++) {
                float row = y + 58 + i * 42;
                round(x + 138, row, 450, 38, 8, 0x16161B, 1);
                text(names[i], x + 150, row + 11, 13, WHITE);
                button(x + 470, row + 8, 24, 24, "-", false);
                button(x + 558, row + 8, 24, 24, "+", false);
                float[] c = COLORS[i == 5 ? hitColor : color];
                if (i == 4 || i == 5) rect(x + 516, row + 12, 20, 16, c[0], c[1], c[2], 1);
                else center(values[i], x + 526, row + 11, 13, WHITE);
            }
        } else {
            List<Module> list = page();
            for (int i = 0; i < list.size(); i++) {
                Module m = list.get(i);
                float cx = x + 138 + (i % 2) * (CARD_W + 8), cy = y + 58 + (i / 2) * 44;
                m.hover += ((inside(mx, my, cx, cy, CARD_W, CARD_H) ? 1 : 0) - m.hover) * 0.2f;
                round(cx, cy, CARD_W, CARD_H, 8, 0x16161B, 1);
                round(cx, cy, CARD_W, CARD_H, 8, 0xFFFFFF, m.hover * 0.06f);
                round(cx + 9, cy + 16, 8, 8, 4, m.on ? ACCENT : 0x3F3F46, 1);
                text(m.name, cx + 25, cy + 3, 13, m.on ? WHITE : 0xB4B4BC);
                text(m.info, cx + 25, cy + 21, 10, MUTED);
                pill(cx + CARD_W - 40, cy + 12, m.on);
            }
        }
        if (tab != GENERAL && maxScroll() > 0) {
            float track = ROWS * 44 - 4, thumb = track * ROWS / (ROWS + maxScroll());
            round(x + PANEL_W - 7, y + 58, 3, track, 1.5f, 0x22222A, 1);
            round(x + PANEL_W - 7, y + 58 + (track - thumb) * Math.min(scroll, maxScroll()) / maxScroll(), 3, thumb, 1.5f, ACCENT, 1);
        }
        String hint = tab == 5 ? "Click destro: sfondo, colore e opacità" : "Click: attiva/disattiva · Click destro: personalizza";
        text(hint, x + 138, y + PANEL_H - 22, 11, MUTED);
    }

    // ---------------------------------------------------------------- testo

    private static final float[] advance = new float[224];

    private static int glyph(char c) {
        return c >= 32 && c < 256 ? c - 32 : c == '‹' ? '<' - 32 : '?' - 32;
    }

    private static float width(String s, float size) {
        float total = 0;
        for (int i = 0; i < s.length(); i++) total += advance[glyph(s.charAt(i))];
        return total * size / 26f;
    }

    private static void center(String s, float cx, float y, float size, int rgb) {
        text(s, cx - width(s, size) / 2, y, size, rgb);
    }

    private static void text(String s, float x, float y, float size, int rgb) {
        GL11.glEnable(GL11.GL_TEXTURE_2D);
        GL11.glBindTexture(GL11.GL_TEXTURE_2D, font);
        color(rgb, 1);
        float k = size / 26f;
        GL11.glBegin(GL11.GL_QUADS);
        for (int i = 0; i < s.length(); i++) {
            int c = glyph(s.charAt(i));
            float u = (c % 16) * 32 / 512f, v = (c / 16) * 36 / 512f, du = 32 / 512f, dv = 36 / 512f;
            GL11.glTexCoord2f(u, v); GL11.glVertex2f(x, y);
            GL11.glTexCoord2f(u, v + dv); GL11.glVertex2f(x, y + 36 * k);
            GL11.glTexCoord2f(u + du, v + dv); GL11.glVertex2f(x + 32 * k, y + 36 * k);
            GL11.glTexCoord2f(u + du, v); GL11.glVertex2f(x + 32 * k, y);
            x += advance[c] * k;
        }
        GL11.glEnd();
        GL11.glDisable(GL11.GL_TEXTURE_2D);
    }

    private static void createFont() {
        BufferedImage image = new BufferedImage(512, 512, BufferedImage.TYPE_INT_ARGB);
        Graphics2D g = image.createGraphics();
        Font face = new Font("Segoe UI", Font.PLAIN, 26);
        if (!face.getFamily().startsWith("Segoe")) face = new Font(Font.SANS_SERIF, Font.PLAIN, 26);
        g.setFont(face);
        g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
        g.setRenderingHint(RenderingHints.KEY_FRACTIONALMETRICS, RenderingHints.VALUE_FRACTIONALMETRICS_ON);
        for (int i = 0; i < 224; i++) {
            g.drawString(String.valueOf((char) (i + 32)), (i % 16) * 32 + 2, (i / 16) * 36 + 27);
            advance[i] = g.getFontMetrics().charWidth((char) (i + 32));
        }
        g.dispose();
        ByteBuffer data = BufferUtils.createByteBuffer(512 * 512 * 4);
        for (int y = 0; y < 512; y++) {
            for (int x = 0; x < 512; x++) data.put((byte) -1).put((byte) -1).put((byte) -1).put((byte) (image.getRGB(x, y) >>> 24));
        }
        data.flip();
        int[] names = {GL11.GL_UNPACK_ALIGNMENT, GL11.GL_UNPACK_ROW_LENGTH, GL11.GL_UNPACK_SKIP_ROWS, GL11.GL_UNPACK_SKIP_PIXELS};
        int[] wanted = {4, 0, 0, 0}, saved = new int[4];
        for (int i = 0; i < 4; i++) {
            saved[i] = GL11.glGetInteger(names[i]);
            GL11.glPixelStorei(names[i], wanted[i]);
        }
        int previous = GL11.glGetInteger(GL11.GL_TEXTURE_BINDING_2D);
        font = GL11.glGenTextures();
        GL11.glBindTexture(GL11.GL_TEXTURE_2D, font);
        GL11.glTexParameteri(GL11.GL_TEXTURE_2D, GL11.GL_TEXTURE_MIN_FILTER, GL11.GL_LINEAR);
        GL11.glTexParameteri(GL11.GL_TEXTURE_2D, GL11.GL_TEXTURE_MAG_FILTER, GL11.GL_LINEAR);
        GL11.glTexImage2D(GL11.GL_TEXTURE_2D, 0, GL11.GL_RGBA8, 512, 512, 0, GL11.GL_RGBA, GL11.GL_UNSIGNED_BYTE, data);
        for (int i = 0; i < 4; i++) GL11.glPixelStorei(names[i], saved[i]);
        GL11.glBindTexture(GL11.GL_TEXTURE_2D, previous);
    }

    // ---------------------------------------------------------------- persistenza

    private static File file() {
        return new File(System.getProperty("onyx.config", "onyx-overlay.properties"));
    }

    private static int number(Properties p, String key, int fallback, int min, int max) {
        try {
            return clamp(Integer.parseInt(p.getProperty(key, "").trim()), min, max);
        } catch (NumberFormatException e) {
            return fallback;
        }
    }

    private static boolean flag(Properties p, String key, boolean fallback) {
        return Boolean.parseBoolean(p.getProperty(key, String.valueOf(fallback)));
    }

    private static void load() {
        loaded = true;
        Properties p = new Properties();
        try (InputStream in = new FileInputStream(file())) {
            p.load(in);
        } catch (IOException e) {
            return;
        }
        for (Module m : ALL) {
            String k = m.id + ".";
            m.on = flag(p, m.id, m.on);
            m.on = flag(p, k + "on", m.on);
            m.x = number(p, k + "x", m.x, 0, 10000);
            m.y = number(p, k + "y", m.y, 0, 10000);
            m.bgOn = flag(p, k + "bgOn", m.bgOn);
            m.bgColor = number(p, k + "bgColor", m.bgColor, 0, 0xFFFFFF);
            m.bgAlpha = number(p, k + "bgAlpha", m.bgAlpha, 0, 100);
            m.cornerRadius = number(p, k + "cornerRadius", m.cornerRadius, 0, 16);
            m.textColor = number(p, k + "textColor", m.textColor, 0, 0xFFFFFF);
            m.accentColor = number(p, k + "accentColor", m.accentColor, 0, 0xFFFFFF);
            m.borderWidth = number(p, k + "borderWidth", m.borderWidth, 0, 3);
            m.modScale = number(p, k + "modScale", m.modScale, 60, 150);
        }
        color = number(p, "color", color, 0, COLORS.length - 1);
        outlineWidth = number(p, "outlineWidth", outlineWidth, 1, 8);
        zoom = number(p, "zoom", zoom, 2, 10);
        cross = number(p, "cross", cross, 2, 20);
        scale = number(p, "scale", scale, 60, 200);
        hitColor = number(p, "hitColor", hitColor, 0, COLORS.length - 1);
        crossStyle = number(p, "crossStyle", crossStyle, 0, 3);
        gridStep = number(p, "gridStep", gridStep, 4, 16);
        gridStep = gridStep < 6 ? 4 : gridStep < 12 ? 8 : 16;
        gridOn = flag(p, "gridOn", gridOn);
        guidesOn = flag(p, "guidesOn", guidesOn);
    }

    private static void save() {
        Properties p = new Properties();
        for (Module m : ALL) {
            String k = m.id + ".";
            p.setProperty(k + "on", String.valueOf(m.on));
            if (m.kind == HUD) {
                p.setProperty(k + "x", String.valueOf(m.x));
                p.setProperty(k + "y", String.valueOf(m.y));
            }
            p.setProperty(k + "bgOn", String.valueOf(m.bgOn));
            p.setProperty(k + "bgColor", String.valueOf(m.bgColor));
            p.setProperty(k + "bgAlpha", String.valueOf(m.bgAlpha));
            p.setProperty(k + "cornerRadius", String.valueOf(m.cornerRadius));
            p.setProperty(k + "textColor", String.valueOf(m.textColor));
            p.setProperty(k + "accentColor", String.valueOf(m.accentColor));
            p.setProperty(k + "borderWidth", String.valueOf(m.borderWidth));
            p.setProperty(k + "modScale", String.valueOf(m.modScale));
        }
        int[] values = {color, outlineWidth, zoom, cross, scale, gridStep, hitColor, crossStyle};
        String[] keys = {"color", "outlineWidth", "zoom", "cross", "scale", "gridStep", "hitColor", "crossStyle"};
        for (int i = 0; i < keys.length; i++) p.setProperty(keys[i], String.valueOf(values[i]));
        p.setProperty("gridOn", String.valueOf(gridOn));
        p.setProperty("guidesOn", String.valueOf(guidesOn));
        try (OutputStream out = new FileOutputStream(file())) {
            p.store(out, "Onyx overlay");
        } catch (IOException e) {
            System.out.println("[Onyx] impossibile salvare: " + e);
        }
    }
}
