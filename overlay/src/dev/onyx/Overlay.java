package dev.onyx;

import java.awt.Font;
import java.awt.Graphics2D;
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

/** HUD e Click GUI (Right Shift) disegnati sopra il frame di Minecraft. */
public final class Overlay {
    private static final class Module {
        final String id, name, info;
        final int category;
        boolean on, bgOn = true;
        int x, y, w, h, bgColor = 0x0B0B0E, textColor = 0xF4F4F5, bgAlpha = 72;
        Module(String id, String name, int category, String info, boolean on, int x, int y) {
            this.id = id; this.name = name; this.category = category; this.info = info; this.on = on; this.x = x; this.y = y;
        }
    }

    private static final Module KEYS = new Module("keystrokes", "Keystrokes", 1, "WASD, Spazio e mouse", true, 8, 90);
    private static final Module CPS = new Module("cps", "CPS", 1, "Clic al secondo", true, 8, 34);
    private static final Module FPS = new Module("fps", "FPS", 1, "Fotogrammi al secondo", true, 8, 8);
    private static final Module CLOCK = new Module("clock", "Orologio", 1, "Ora locale", false, 120, 8);
    private static final Module SESSION = new Module("session", "Tempo di gioco", 1, "Durata della sessione", false, 120, 34);
    private static final Module MEMORY = new Module("memory", "Memoria", 1, "RAM usata dal gioco", false, 120, 60);
    private static final Module CROSS = new Module("crosshair", "Mirino", 2, "Mirino personalizzato", false, 0, 0);
    private static final Module ZOOM = new Module("zoom", "Zoom", 2, "Tieni premuto C", true, 0, 0);
    private static final Module BRIGHT = new Module("fullbright", "Fullbright", 3, "Luce al massimo", false, 0, 0);
    private static final Module OUTLINE = new Module("outline", "Contorno blocco", 3, "Colore e spessore", false, 0, 0);
    private static final Module SPRINT = new Module("togglesprint", "ToggleSprint", 2, "Ctrl sinistro", false, 0, 0);
    private static final Module[] ALL = {KEYS, CPS, FPS, CLOCK, SESSION, MEMORY, CROSS, ZOOM, BRIGHT, OUTLINE, SPRINT};
    private static final Module[] HUD = {KEYS, CPS, FPS, CLOCK, SESSION, MEMORY};

    private static final float[][] COLORS = {{1, 1, 1}, {0, 0.9f, 1}, {0.3f, 1, 0.4f}, {1, 0.3f, 0.3f}, {1, 0.85f, 0.2f}, {0.75f, 0.5f, 1}};
    private static int color = 1, outlineWidth = 3, zoom = 4, cross = 6, scale = 100;

    private static final long START = System.currentTimeMillis();
    private static final ArrayDeque<Long> left = new ArrayDeque<>(), right = new ArrayDeque<>();
    private static final float[] press = new float[7];
    private static boolean open, hudEditMode, shiftWas, f6Was, leftWas, rightWas, grabbedBefore, sprinting, drawing, own, loaded, dead;
    private static Module dragging, inspector;
    private static int dragX, dragY, frames, fps, font = -1, gridStep = 8, inspectorPosX, inspectorPosY;
    private static long second = System.currentTimeMillis();

    public static boolean blocked() {
        return (open || hudEditMode) && !own;
    }

    public static float fov(float value) {
        return !dead && ZOOM.on && !open && Keyboard.isCreated() && Mouse.isGrabbed() && Keyboard.isKeyDown(Keyboard.KEY_C) ? value / zoom : value;
    }

    public static float lineWidth(float width) {
        if (dead || drawing || !OUTLINE.on || width != 2.0f) return width;
        FloatBuffer c = BufferUtils.createFloatBuffer(16);
        GL11.glGetFloat(GL11.GL_CURRENT_COLOR, c);
        // Minecraft disegna il contorno del blocco in nero con alpha 0,4.
        if (c.get(0) != 0 || c.get(1) != 0 || c.get(2) != 0 || Math.abs(c.get(3) - 0.4f) > 0.01f) return width;
        float[] rgb = COLORS[color];
        GL11.glColor4f(rgb[0], rgb[1], rgb[2], 1);
        return outlineWidth;
    }

    public static void lightmap(int level, int x, int y, int w, int h, IntBuffer pixels) {
        if (dead || !BRIGHT.on || level != 0 || x != 0 || y != 0 || w != 16 || h != 16 || pixels == null) return;
        // Solo la lightmap è una texture intera 16x16; gli sprite stanno in un atlante grande.
        if (GL11.glGetTexLevelParameteri(GL11.GL_TEXTURE_2D, 0, GL11.GL_TEXTURE_WIDTH) != 16) return;
        for (int i = pixels.position(), end = Math.min(pixels.limit(), i + 256); i < end; i++) pixels.put(i, -1);
    }

    public static boolean keyState(boolean state) {
        if (dead || own || !SPRINT.on || Keyboard.getEventKey() != Keyboard.KEY_LCONTROL || !Mouse.isGrabbed()) return state;
        if (state && !Keyboard.isRepeatEvent()) sprinting = !sprinting;
        return sprinting;
    }

    public static void frame() {
        if (dead || !Display.isCreated() || !Keyboard.isCreated() || !Mouse.isCreated()) return;
        try {
            if (!loaded) load();
            update();
            draw();
        } catch (Throwable t) {
            // Un errore dell'overlay non deve mai fermare il gioco.
            dead = true;
            open = false;
            System.out.println("[Onyx] overlay disattivato: " + t);
        }
    }

    private static void update() {
        long now = System.currentTimeMillis();
        frames++;
        if (now - second >= 1000) {
            fps = (int) (frames * 1000 / (now - second));
            frames = 0;
            second = now;
        }
        boolean l = Mouse.isButtonDown(0), r = Mouse.isButtonDown(1);
        if (l && !leftWas && !open) left.add(now);
        if (r && !rightWas && !open) right.add(now);
        leftWas = l;
        rightWas = r;
        while (!left.isEmpty() && now - left.peek() > 1000) left.poll();
        while (!right.isEmpty() && now - right.peek() > 1000) right.poll();

        boolean shift = Keyboard.isKeyDown(Keyboard.KEY_RSHIFT);
        if (shift && !shiftWas && (open || Mouse.isGrabbed())) toggle();
        shiftWas = shift;
        boolean f6 = Keyboard.isKeyDown(Keyboard.KEY_F6);
        if (f6 && !f6Was && !open) setHudEdit(!hudEditMode);
        f6Was = f6;
        if (!open && !hudEditMode) return;
        own = true;
        try {
            while (Keyboard.next()) {
                if (Keyboard.getEventKeyState() && Keyboard.getEventKey() == Keyboard.KEY_ESCAPE) {
                    if (open) toggle(); else if (hudEditMode) setHudEdit(false);
                }
            }
            while (Mouse.next()) {
                if (open) mouse(Mouse.getEventX(), Display.getHeight() - Mouse.getEventY(), Mouse.getEventButton(), Mouse.getEventButtonState());
            }
            if (dragging != null) {
                if (Mouse.isButtonDown(0)) {
                    int nx = (int) (Mouse.getX() / factor()) - dragX;
                    int ny = (int) ((Display.getHeight() - Mouse.getY()) / factor()) - dragY;
                    dragging.x = clamp(Math.round(nx / (float) gridStep) * gridStep, 0, (int) (Display.getWidth() / factor()) - dragging.w);
                    dragging.y = clamp(Math.round(ny / (float) gridStep) * gridStep, 0, (int) (Display.getHeight() / factor()) - dragging.h);
                } else {
                    dragging = null;
                    save();
                }
            }
        } finally {
            own = false;
        }
    }

    private static void setHudEdit(boolean enabled) {
        hudEditMode = enabled;
        inspector = null;
        dragging = null;
        if (enabled) {
            grabbedBefore = Mouse.isGrabbed();
            Mouse.setGrabbed(false);
        } else {
            save();
            Mouse.setGrabbed(grabbedBefore);
        }
    }

    private static void toggle() {
        open = !open;
        dragging = null;
        inspector = null;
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

    private static final int PANEL_W = 580, PANEL_H = 384, CARD_W = 210, CARD_H = 44;
    private static final String[] TABS = {"Tutti", "HUD", "PvP", "Visuale", "Impostazioni"};
    private static int tab;

    /** Scala del menu in base alla finestra, così resta leggibile e non esce mai dallo schermo. */
    private static float ui() {
        return Math.max(0.5f, Math.min(2f, Math.min(Display.getWidth() / 640f, Display.getHeight() / 420f)));
    }
    private static int panelX() { return (int) ((Display.getWidth() / ui() - PANEL_W) / 2); }
    private static int panelY() { return (int) ((Display.getHeight() / ui() - PANEL_H) / 2); }
    private static float factor() { return scale / 100f * Math.max(1f, Display.getHeight() / 600f); }
    private static int clamp(int v, int min, int max) { return Math.max(min, Math.min(v, Math.max(min, max))); }
    private static boolean inside(int px, int py, int x, int y, int w, int h) {
        return px >= x && px < x + w && py >= y && py < y + h;
    }

    private static List<Module> visible() {
        List<Module> list = new ArrayList<>();
        for (Module m : ALL) if (tab == 0 || m.category == tab) list.add(m);
        return list;
    }

    private static void mouse(int mx, int my, int button, boolean down) {
        if (!down || button < 0 || button > 1) return;
        int px = (int) (mx / ui()), py = (int) (my / ui()), x = panelX(), y = panelY();
        if (inspector != null) {
            int ix = inspectorX(), iy = inspectorY();
            if (inside(px, py, ix, iy, 190, 150)) {
                int row = (py - iy - 30) / 28;
                if (row == 0) inspector.bgOn = !inspector.bgOn;
                else if (row == 1) inspector.bgAlpha = clamp(inspector.bgAlpha + (px < ix + 95 ? -10 : 10), 0, 100);
                else if (row == 2) inspector.bgColor = palette(inspector.bgColor);
                else if (row == 3) inspector.textColor = palette(inspector.textColor);
                else if (row == 4) gridStep = gridStep == 4 ? 8 : gridStep == 8 ? 16 : 4;
                save();
                return;
            }
            inspector = null;
        }
        if (open && inside(px, py, x, y, PANEL_W, PANEL_H)) {
            for (int i = 0; i < TABS.length; i++) if (inside(px, py, x + 10, y + 56 + i * 34, 110, 30)) tab = i;
            if (tab == 4) {
                for (int i = 0; i < 5; i++) {
                    int row = y + 56 + i * 50;
                    if (inside(px, py, x + 452, row + 10, 24, 24)) change(i, -1);
                    if (inside(px, py, x + 536, row + 10, 24, 24)) change(i, 1);
                }
            } else {
                List<Module> list = visible();
                for (int i = 0; i < list.size(); i++) {
                    int cx = x + 130 + (i % 2) * (CARD_W + 10), cy = y + 56 + (i / 2) * 50;
                    if (inside(px, py, cx, cy, CARD_W, CARD_H)) {
                        if (button == 1) openInspector(list.get(i), px, py);
                        else {
                            list.get(i).on = !list.get(i).on;
                            if (list.get(i) == SPRINT) sprinting = false;
                        }
                    }
                }
            }
            save();
            return;
        }
        if (hudEditMode || open) {
            int hx = (int) (mx / factor()), hy = (int) (my / factor());
            for (Module m : HUD) if (m.on && inside(hx, hy, m.x, m.y, m.w, m.h)) {
                if (button == 1) openInspector(m, (int) (mx / ui()), (int) (my / ui()));
                else {
                    dragging = m;
                    dragX = hx - m.x;
                    dragY = hy - m.y;
                }
                return;
            }
            if (hudEditMode && button == 1) inspector = null;
        }
    }

    private static int palette(int current) {
        int[] colors = {0x0B0B0E, 0x15151B, 0x20232A, 0x00D9F5, 0xFFFFFF, 0xA6FFCB, 0xFFB86B, 0xFF6B78, 0xA78BFA};
        for (int i = 0; i < colors.length; i++) if (colors[i] == current) return colors[(i + 1) % colors.length];
        return colors[0];
    }

    private static void openInspector(Module module, int x, int y) {
        inspector = module;
        inspectorPosX = clamp(x, 8, (int) (Display.getWidth() / ui()) - 198);
        inspectorPosY = clamp(y, 8, (int) (Display.getHeight() / ui()) - 158);
    }
    private static int inspectorX() { return inspectorPosX; }
    private static int inspectorY() { return inspectorPosY; }

    private static void change(int setting, int step) {
        switch (setting) {
            case 0: scale = clamp(scale + 10 * step, 60, 200); break;
            case 1: zoom = clamp(zoom + step, 2, 10); break;
            case 2: cross = clamp(cross + step, 2, 20); break;
            case 3: outlineWidth = clamp(outlineWidth + step, 1, 8); break;
            default: color = (color + step + COLORS.length) % COLORS.length; break;
        }
    }

    private static void draw() {
        if (font < 0) createFont();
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
            if (open || hudEditMode || Mouse.isGrabbed()) {
                if (CROSS.on && !open) crosshair(width / 2, height / 2);
                GL11.glPushMatrix();
                GL11.glScalef(factor(), factor(), 1);
                if (hudEditMode) drawGrid();
                hud();
                GL11.glPopMatrix();
            }
            if (open) {
                rect(0, 0, width, height, 0, 0, 0, 0.45f);
                GL11.glPushMatrix();
                GL11.glScalef(ui(), ui(), 1);
                menu();
                GL11.glPopMatrix();
            }
            if (inspector != null) {
                GL11.glPushMatrix();
                GL11.glScalef(ui(), ui(), 1);
                inspector();
                GL11.glPopMatrix();
            }
            if (hudEditMode) {
                String edit = "HUD EDITOR  ·  F6 / ESC per uscire  ·  click destro: impostazioni";
                round(12, 12, (int) width(edit, 11) + 22, 28, 5, 0x101116, 0.92f);
                text(edit, 22, 19, 11, WHITE);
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

    /** Rettangolo con angoli arrotondati. */
    private static void round(int x, int y, int w, int h, int radius, int rgb, float alpha) {
        GL11.glColor4f((rgb >> 16 & 255) / 255f, (rgb >> 8 & 255) / 255f, (rgb & 255) / 255f, alpha);
        GL11.glBegin(GL11.GL_POLYGON);
        int[][] corners = {{x + w - radius, y + radius, 270}, {x + w - radius, y + h - radius, 0},
                {x + radius, y + h - radius, 90}, {x + radius, y + radius, 180}};
        for (int[] c : corners) {
            for (int a = 0; a <= 90; a += 15) {
                double angle = Math.toRadians(c[2] + a);
                GL11.glVertex2f(c[0] + (float) (Math.cos(angle) * radius), c[1] + (float) (Math.sin(angle) * radius));
            }
        }
        GL11.glEnd();
    }

    private static void rect(int x, int y, int w, int h, float r, float g, float b, float a) {
        GL11.glColor4f(r, g, b, a);
        GL11.glBegin(GL11.GL_QUADS);
        GL11.glVertex2f(x, y);
        GL11.glVertex2f(x, y + h);
        GL11.glVertex2f(x + w, y + h);
        GL11.glVertex2f(x + w, y);
        GL11.glEnd();
    }

    private static final int WHITE = 0xF4F4F5, MUTED = 0x8B8B94;
    private static final float[] advance = new float[224];

    private static float width(String s, float size) {
        float total = 0;
        for (int i = 0; i < s.length(); i++) total += advance[glyph(s.charAt(i))];
        return total * size / 26f;
    }

    private static int glyph(char c) {
        return c >= 32 && c < 256 ? c - 32 : '?' - 32;
    }

    private static void text(String s, float x, float y, float size, int rgb) {
        GL11.glEnable(GL11.GL_TEXTURE_2D);
        GL11.glBindTexture(GL11.GL_TEXTURE_2D, font);
        GL11.glColor4f((rgb >> 16 & 255) / 255f, (rgb >> 8 & 255) / 255f, (rgb & 255) / 255f, 1);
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

    private static void center(String s, float cx, float y, float size, int rgb) {
        text(s, cx - width(s, size) / 2, y, size, rgb);
    }

    private static void box(Module m, String s) {
        m.w = (int) width(s, 13) + 16;
        m.h = 22;
        if (m.bgOn && m.bgAlpha > 0) round(m.x, m.y, m.w, m.h, 4, m.bgColor, m.bgAlpha / 100f);
        text(s, m.x + 8, m.y + 2, 13, m.textColor);
        if (hudEditMode) outline(m.x, m.y, m.w, m.h, 0x00D9F5, 0.9f);
    }

    private static void outline(int x, int y, int w, int h, int rgb, float alpha) {
        float r = (rgb >> 16 & 255) / 255f, g = (rgb >> 8 & 255) / 255f, b = (rgb & 255) / 255f;
        rect(x, y, w, 1, r, g, b, alpha); rect(x, y + h - 1, w, 1, r, g, b, alpha);
        rect(x, y, 1, h, r, g, b, alpha); rect(x + w - 1, y, 1, h, r, g, b, alpha);
    }

    private static void drawGrid() {
        int w = (int) (Display.getWidth() / factor()), h = (int) (Display.getHeight() / factor());
        for (int x = 0; x < w; x += gridStep) rect(x, 0, 1, h, 0.55f, 0.65f, 0.75f, x % (gridStep * 4) == 0 ? 0.10f : 0.035f);
        for (int y = 0; y < h; y += gridStep) rect(0, y, w, 1, 0.55f, 0.65f, 0.75f, y % (gridStep * 4) == 0 ? 0.10f : 0.035f);
    }

    private static void inspector() {
        int x = inspectorX(), y = inspectorY();
        round(x, y, 190, 150, 7, 0x111217, 0.98f);
        text(inspector.name, x + 12, y + 9, 13, WHITE);
        rect(x + 10, y + 27, 170, 1, 0.25f, 0.26f, 0.30f, 1);
        String[] labels = {"Background", "Opacita'", "Colore sfondo", "Colore testo", "Griglia"};
        String[] values = {inspector.bgOn ? "ON" : "OFF", inspector.bgAlpha + "%", "CAMBIA", "CAMBIA", gridStep + " px"};
        for (int i = 0; i < labels.length; i++) {
            int ry = y + 34 + i * 22;
            text(labels[i], x + 12, ry, 10, MUTED);
            text(values[i], x + 116, ry, 10, WHITE);
            if (i == 2) rect(x + 164, ry - 1, 12, 12, ((inspector.bgColor >> 16) & 255) / 255f, ((inspector.bgColor >> 8) & 255) / 255f, (inspector.bgColor & 255) / 255f, 1);
            if (i == 3) rect(x + 164, ry - 1, 12, 12, ((inspector.textColor >> 16) & 255) / 255f, ((inspector.textColor >> 8) & 255) / 255f, (inspector.textColor & 255) / 255f, 1);
        }
    }

    private static void key(int index, boolean down, String label, int x, int y, int w) {
        press[index] += ((down ? 1 : 0) - press[index]) * 0.35f;
        float p = press[index];
        int shade = 11 + (int) (p * 220);
        if (KEYS.bgOn && KEYS.bgAlpha > 0) round(x, y, w, 28, 5, KEYS.bgColor, KEYS.bgAlpha / 100f);
        else if (p > 0.02f) round(x, y, w, 28, 5, shade << 16 | shade << 8 | (shade + 3), p * 0.45f);
        center(label, x + w / 2f, y + 5, 13, p > 0.5f ? 0x09090B : KEYS.textColor);
    }

    private static void hud() {
        if (FPS.on) box(FPS, "FPS " + fps);
        if (CPS.on) box(CPS, "CPS " + left.size() + " | " + right.size());
        if (CLOCK.on) box(CLOCK, new SimpleDateFormat("HH:mm").format(new Date()));
        if (SESSION.on) {
            long s = (System.currentTimeMillis() - START) / 1000;
            box(SESSION, String.format("%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60));
        }
        if (MEMORY.on) {
            Runtime rt = Runtime.getRuntime();
            box(MEMORY, "RAM " + (rt.totalMemory() - rt.freeMemory()) / 1048576 + " MB");
        }
        if (KEYS.on) {
            int x = KEYS.x, y = KEYS.y;
            KEYS.w = 92;
            KEYS.h = 122;
            key(0, Keyboard.isKeyDown(Keyboard.KEY_W), "W", x + 31, y, 30);
            key(1, Keyboard.isKeyDown(Keyboard.KEY_A), "A", x, y + 31, 30);
            key(2, Keyboard.isKeyDown(Keyboard.KEY_S), "S", x + 31, y + 31, 30);
            key(3, Keyboard.isKeyDown(Keyboard.KEY_D), "D", x + 62, y + 31, 30);
            key(4, Mouse.isButtonDown(0), "LMB", x, y + 62, 45);
            key(5, Mouse.isButtonDown(1), "RMB", x + 47, y + 62, 45);
            key(6, Keyboard.isKeyDown(Keyboard.KEY_SPACE), "---", x, y + 93, 92);
        }
    }

    private static void crosshair(int cx, int cy) {
        float[] c = COLORS[color];
        rect(cx - cross, cy - 1, cross * 2, 2, c[0], c[1], c[2], 1);
        rect(cx - 1, cy - cross, 2, cross * 2, c[0], c[1], c[2], 1);
    }

    private static void menu() {
        int x = panelX(), y = panelY();
        round(x - 1, y - 1, PANEL_W + 2, PANEL_H + 2, 13, 0x2A2A32, 1);
        round(x, y, PANEL_W, PANEL_H, 10, 0x0E0E11, 0.98f);
        text("ONYX", x + 18, y + 12, 22, WHITE);
        text("Click GUI", x + 22 + width("ONYX", 22) + 8, y + 17, 13, MUTED);
        String hint = "Right Shift o Esc per chiudere";
        text(hint, x + PANEL_W - 18 - width(hint, 12), y + 17, 12, MUTED);
        rect(x, y + 46, PANEL_W, 1, 0.14f, 0.14f, 0.17f, 1);
        int mx = (int) (Mouse.getX() / ui()), my = (int) ((Display.getHeight() - Mouse.getY()) / ui());
        for (int i = 0; i < TABS.length; i++) {
            int ty = y + 56 + i * 34;
            boolean hover = inside(mx, my, x + 10, ty, 110, 30);
            if (i == tab || hover) round(x + 10, ty, 110, 30, 7, i == tab ? 0x24242B : 0x17171C, 1);
            text(TABS[i], x + 22, ty + 6, 13, i == tab ? WHITE : MUTED);
        }
        float[] accent = COLORS[color];
        if (tab == 4) {
            String[] names = {"Scala HUD", "Ingrandimento zoom", "Dimensione mirino", "Spessore contorno", "Colore di contorno e mirino"};
            String[] values = {scale + "%", zoom + "x", String.valueOf(cross), String.valueOf(outlineWidth), ""};
            for (int i = 0; i < 5; i++) {
                int row = y + 56 + i * 50;
                round(x + 130, row, 440, CARD_H, 8, 0x16161B, 1);
                text(names[i], x + 144, row + 13, 13, WHITE);
                for (int side = 0; side < 2; side++) {
                    int bx = x + (side == 0 ? 452 : 536);
                    round(bx, row + 10, 24, 24, 6, inside(mx, my, bx, row + 10, 24, 24) ? 0x34343D : 0x24242B, 1);
                    center(side == 0 ? "-" : "+", bx + 12, row + 13, 14, WHITE);
                }
                if (i == 4) rect(x + 496, row + 14, 20, 16, accent[0], accent[1], accent[2], 1);
                else center(values[i], x + 506, row + 13, 13, WHITE);
            }
        } else {
            List<Module> list = visible();
            for (int i = 0; i < list.size(); i++) {
                Module m = list.get(i);
                int cx = x + 130 + (i % 2) * (CARD_W + 10), cy = y + 56 + (i / 2) * 50;
                boolean hover = inside(mx, my, cx, cy, CARD_W, CARD_H);
                round(cx, cy, CARD_W, CARD_H, 8, hover ? 0x1E1E25 : 0x16161B, 1);
                text(m.name, cx + 12, cy + 5, 13, m.on ? WHITE : 0xB4B4BC);
                text(m.info, cx + 12, cy + 23, 10, MUTED);
                round(cx + CARD_W - 42, cy + 14, 30, 16, 8, m.on ? 0xE4E4E7 : 0x2C2C34, 1);
                round(cx + CARD_W - (m.on ? 26 : 40), cy + 16, 12, 12, 6, m.on ? 0x0E0E11 : 0x8B8B94, 1);
            }
        }
        String mods = System.getProperty("onyx.mods", "");
        int count = mods.isEmpty() ? 0 : mods.split(";").length;
        text(count + " mod attive  ·  F6: HUD Editor  ·  click destro: personalizza elemento", x + 130, y + PANEL_H - 24, 10, MUTED);
    }

    private static void createFont() {
        BufferedImage image = new BufferedImage(512, 512, BufferedImage.TYPE_INT_ARGB);
        Graphics2D g = image.createGraphics();
        // Segoe UI su Windows; altrove Java ripiega sul font sans predefinito.
        Font face = new Font("Segoe UI", Font.PLAIN, 26);
        if (!face.getFamily().startsWith("Segoe")) face = new Font(Font.SANS_SERIF, Font.PLAIN, 26);
        g.setFont(face);
        g.setRenderingHint(java.awt.RenderingHints.KEY_TEXT_ANTIALIASING, java.awt.RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
        g.setRenderingHint(java.awt.RenderingHints.KEY_FRACTIONALMETRICS, java.awt.RenderingHints.VALUE_FRACTIONALMETRICS_ON);
        for (int i = 0; i < 224; i++) {
            String c = String.valueOf((char) (i + 32));
            g.drawString(c, (i % 16) * 32 + 2, (i / 16) * 36 + 27);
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

    private static File file() {
        return new File(System.getProperty("onyx.config", "onyx-overlay.properties"));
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
            m.on = Boolean.parseBoolean(p.getProperty(m.id, String.valueOf(m.on)));
            m.x = number(p, m.id + ".x", m.x);
            m.y = number(p, m.id + ".y", m.y);
            m.bgOn = Boolean.parseBoolean(p.getProperty(m.id + ".bgOn", "true"));
            m.bgColor = (int) parseLong(p.getProperty(m.id + ".bgColor"), m.bgColor);
            m.textColor = (int) parseLong(p.getProperty(m.id + ".textColor"), m.textColor);
            m.bgAlpha = clamp(number(p, m.id + ".bgAlpha", m.bgAlpha), 0, 100);
        }
        gridStep = clamp(number(p, "gridStep", gridStep), 4, 16);
        color = clamp(number(p, "color", color), 0, COLORS.length - 1);
        outlineWidth = clamp(number(p, "outlineWidth", outlineWidth), 1, 8);
        zoom = clamp(number(p, "zoom", zoom), 2, 10);
        cross = clamp(number(p, "cross", cross), 2, 20);
        scale = clamp(number(p, "scale", scale), 60, 200);
    }

    private static long parseLong(String value, long fallback) {
        try { return Long.parseLong(value); } catch (NumberFormatException e) { return fallback; }
    }

    private static int number(Properties p, String key, int fallback) {
        try {
            return Integer.parseInt(p.getProperty(key, ""));
        } catch (NumberFormatException e) {
            return fallback;
        }
    }

    private static void save() {
        Properties p = new Properties();
        for (Module m : ALL) {
            p.setProperty(m.id, String.valueOf(m.on));
            p.setProperty(m.id + ".x", String.valueOf(m.x));
            p.setProperty(m.id + ".y", String.valueOf(m.y));
            p.setProperty(m.id + ".bgOn", String.valueOf(m.bgOn));
            p.setProperty(m.id + ".bgColor", String.valueOf(m.bgColor));
            p.setProperty(m.id + ".textColor", String.valueOf(m.textColor));
            p.setProperty(m.id + ".bgAlpha", String.valueOf(m.bgAlpha));
        }
        p.setProperty("gridStep", String.valueOf(gridStep));
        p.setProperty("color", String.valueOf(color));
        p.setProperty("outlineWidth", String.valueOf(outlineWidth));
        p.setProperty("zoom", String.valueOf(zoom));
        p.setProperty("cross", String.valueOf(cross));
        p.setProperty("scale", String.valueOf(scale));
        try (OutputStream out = new FileOutputStream(file())) {
            p.store(out, "Onyx overlay");
        } catch (IOException e) {
            System.out.println("[Onyx] impossibile salvare: " + e);
        }
    }
}
