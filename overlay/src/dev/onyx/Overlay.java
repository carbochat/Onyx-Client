package dev.onyx;

import java.awt.Font;
import java.awt.Graphics2D;
import java.awt.image.BufferedImage;
import java.io.*;
import java.nio.*;
import java.text.SimpleDateFormat;
import java.util.*;
import org.lwjgl.BufferUtils;
import org.lwjgl.input.Keyboard;
import org.lwjgl.input.Mouse;
import org.lwjgl.opengl.*;

/** HUD e Click GUI (Right Shift) disegnati sopra il frame di Minecraft. */
public final class Overlay {
    private static final class Module {
        final String id, name;
        boolean on;
        int x, y, w, h;
        Module(String id, String name, boolean on, int x, int y) {
            this.id = id; this.name = name; this.on = on; this.x = x; this.y = y;
        }
    }

    private static final Module KEYS = new Module("keystrokes", "Keystrokes", true, 8, 90);
    private static final Module CPS = new Module("cps", "CPS", true, 8, 34);
    private static final Module FPS = new Module("fps", "FPS", true, 8, 8);
    private static final Module CLOCK = new Module("clock", "Orologio", false, 120, 8);
    private static final Module SESSION = new Module("session", "Tempo di gioco", false, 120, 34);
    private static final Module MEMORY = new Module("memory", "Memoria", false, 120, 60);
    private static final Module CROSS = new Module("crosshair", "Mirino", false, 0, 0);
    private static final Module ZOOM = new Module("zoom", "Zoom (tieni C)", true, 0, 0);
    private static final Module BRIGHT = new Module("fullbright", "Fullbright", false, 0, 0);
    private static final Module OUTLINE = new Module("outline", "Contorno blocco", false, 0, 0);
    private static final Module SPRINT = new Module("togglesprint", "ToggleSprint (Ctrl sin.)", false, 0, 0);
    private static final Module[] ALL = {KEYS, CPS, FPS, CLOCK, SESSION, MEMORY, CROSS, ZOOM, BRIGHT, OUTLINE, SPRINT};
    private static final Module[] HUD = {KEYS, CPS, FPS, CLOCK, SESSION, MEMORY};

    private static final float[][] COLORS = {{1, 1, 1}, {0, 0.9f, 1}, {0.3f, 1, 0.4f}, {1, 0.3f, 0.3f}, {1, 0.85f, 0.2f}, {0.75f, 0.5f, 1}};
    private static int color = 1, outlineWidth = 3, zoom = 4, cross = 6, scale = 100;

    private static final long START = System.currentTimeMillis();
    private static final ArrayDeque<Long> left = new ArrayDeque<>(), right = new ArrayDeque<>();
    private static final float[] press = new float[7];
    private static boolean open, shiftWas, leftWas, rightWas, grabbedBefore, sprinting, drawing, own, loaded, dead;
    private static Module dragging;
    private static int dragX, dragY, frames, fps, font = -1;
    private static long second = System.currentTimeMillis();

    public static boolean blocked() {
        return open && !own;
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
        if (!open) return;
        own = true;
        try {
            while (Keyboard.next()) {
                if (Keyboard.getEventKeyState() && Keyboard.getEventKey() == Keyboard.KEY_ESCAPE) toggle();
            }
            while (Mouse.next()) {
                if (open) mouse(Mouse.getEventX(), Display.getHeight() - Mouse.getEventY(), Mouse.getEventButton(), Mouse.getEventButtonState());
            }
            if (dragging != null) {
                if (Mouse.isButtonDown(0)) {
                    dragging.x = clamp((int) (Mouse.getX() / factor()) - dragX, 0, (int) (Display.getWidth() / factor()) - dragging.w);
                    dragging.y = clamp((int) ((Display.getHeight() - Mouse.getY()) / factor()) - dragY, 0, (int) (Display.getHeight() / factor()) - dragging.h);
                } else {
                    dragging = null;
                    save();
                }
            }
        } finally {
            own = false;
        }
    }

    private static void toggle() {
        open = !open;
        dragging = null;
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

    private static final int PANEL_W = 420, ROW = 24;

    private static int panelX() { return (Display.getWidth() - PANEL_W) / 2; }
    private static int panelY() { return Math.max(0, (Display.getHeight() - 440) / 2); }
    private static float factor() { return scale / 100f; }
    private static int clamp(int v, int min, int max) { return Math.max(min, Math.min(v, Math.max(min, max))); }

    /** Righe sotto i moduli: etichetta e valore, clic sinistro aumenta, destro diminuisce. */
    private static String[] settings() {
        return new String[] {"Scala HUD: " + scale + "%", "Zoom: " + zoom + "x", "Dimensione mirino: " + cross,
                "Spessore contorno: " + outlineWidth, "Colore contorno/mirino"};
    }

    private static void mouse(int mx, int my, int button, boolean down) {
        if (!down || button < 0 || button > 1) return;
        int x = panelX(), y = panelY() + 34;
        if (mx >= x && mx < x + PANEL_W && my >= y) {
            int row = (my - y) / ROW;
            if (row < ALL.length) {
                ALL[row].on = !ALL[row].on;
                if (ALL[row] == SPRINT) sprinting = false;
            } else {
                int step = button == 0 ? 1 : -1;
                switch (row - ALL.length) {
                    case 0: scale = clamp(scale + 10 * step, 60, 200); break;
                    case 1: zoom = clamp(zoom + step, 2, 10); break;
                    case 2: cross = clamp(cross + step, 2, 20); break;
                    case 3: outlineWidth = clamp(outlineWidth + step, 1, 8); break;
                    case 4: color = (color + step + COLORS.length) % COLORS.length; break;
                    default: break;
                }
            }
            save();
            return;
        }
        for (Module m : HUD) {
            int hx = (int) (mx / factor()), hy = (int) (my / factor());
            if (m.on && button == 0 && hx >= m.x && hx < m.x + m.w && hy >= m.y && hy < m.y + m.h) {
                dragging = m;
                dragX = hx - m.x;
                dragY = hy - m.y;
                return;
            }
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
            GL11.glMatrixMode(GL11.GL_PROJECTION);
            GL11.glPushMatrix();
            GL11.glLoadIdentity();
            GL11.glOrtho(0, width, height, 0, -1, 1);
            GL11.glMatrixMode(GL11.GL_MODELVIEW);
            GL11.glPushMatrix();
            GL11.glLoadIdentity();
            GL11.glViewport(0, 0, width, height);
            if (GLContext.getCapabilities().OpenGL13) {
                GL13.glActiveTexture(GL13.GL_TEXTURE1);
                GL11.glDisable(GL11.GL_TEXTURE_2D);
                GL13.glActiveTexture(GL13.GL_TEXTURE0);
            }
            for (int cap : new int[] {GL11.GL_DEPTH_TEST, GL11.GL_CULL_FACE, GL11.GL_LIGHTING, GL11.GL_ALPHA_TEST, GL11.GL_FOG, GL11.GL_SCISSOR_TEST, GL11.GL_TEXTURE_2D}) {
                GL11.glDisable(cap);
            }
            GL11.glEnable(GL11.GL_BLEND);
            GL11.glBlendFunc(GL11.GL_SRC_ALPHA, GL11.GL_ONE_MINUS_SRC_ALPHA);
            if (open || Mouse.isGrabbed()) {
                if (CROSS.on && !open) crosshair(width / 2, height / 2);
                GL11.glPushMatrix();
                GL11.glScalef(factor(), factor(), 1);
                hud();
                GL11.glPopMatrix();
            }
            if (open) menu(width, height);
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

    private static void rect(int x, int y, int w, int h, float r, float g, float b, float a) {
        GL11.glColor4f(r, g, b, a);
        GL11.glBegin(GL11.GL_QUADS);
        GL11.glVertex2f(x, y);
        GL11.glVertex2f(x, y + h);
        GL11.glVertex2f(x + w, y + h);
        GL11.glVertex2f(x + w, y);
        GL11.glEnd();
    }

    private static void text(String s, int x, int y) {
        GL11.glEnable(GL11.GL_TEXTURE_2D);
        GL11.glBindTexture(GL11.GL_TEXTURE_2D, font);
        GL11.glColor4f(1, 1, 1, 1);
        GL11.glBegin(GL11.GL_QUADS);
        for (int i = 0; i < s.length(); i++, x += 9) {
            int c = s.charAt(i) - 32;
            if (c < 0 || c >= 224) c = '?' - 32;
            float u = (c % 16) / 16f, v = (c / 16) * 32 / 512f, du = 11 / 256f, dv = 28 / 512f;
            GL11.glTexCoord2f(u, v); GL11.glVertex2f(x, y);
            GL11.glTexCoord2f(u, v + dv); GL11.glVertex2f(x, y + 18);
            GL11.glTexCoord2f(u + du, v + dv); GL11.glVertex2f(x + 11, y + 18);
            GL11.glTexCoord2f(u + du, v); GL11.glVertex2f(x + 11, y);
        }
        GL11.glEnd();
        GL11.glDisable(GL11.GL_TEXTURE_2D);
    }

    private static void box(Module m, String s) {
        m.w = s.length() * 9 + 14;
        m.h = 22;
        rect(m.x, m.y, m.w, m.h, 0.03f, 0.03f, 0.04f, 0.65f);
        text(s, m.x + 7, m.y + 2);
    }

    private static void key(int index, boolean down, String label, int x, int y, int w) {
        press[index] += ((down ? 1 : 0) - press[index]) * 0.35f;
        float p = press[index];
        rect(x, y, w, 28, 0.03f + 0.85f * p, 0.03f + 0.85f * p, 0.04f + 0.85f * p, 0.65f);
        text(label, x + (w - label.length() * 9) / 2, y + 5);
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

    private static void menu(int width, int height) {
        int x = panelX(), y = panelY();
        String[] settings = settings();
        rect(0, 0, width, height, 0, 0, 0, 0.35f);
        rect(x, y, PANEL_W, 34 + (ALL.length + settings.length) * ROW + 30, 0.04f, 0.04f, 0.05f, 0.96f);
        text("ONYX  -  Right Shift / Esc per chiudere", x + 12, y + 8);
        int row = y + 34;
        for (Module m : ALL) {
            rect(x + 8, row + 1, PANEL_W - 16, ROW - 2, 0.07f, 0.07f, 0.09f, 1);
            text(m.name, x + 16, row + 3);
            rect(x + PANEL_W - 52, row + 5, 34, 14, m.on ? 0.89f : 0.16f, m.on ? 0.89f : 0.16f, m.on ? 0.91f : 0.19f, 1);
            rect(x + PANEL_W - (m.on ? 32 : 50), row + 7, 12, 10, m.on ? 0.04f : 0.5f, m.on ? 0.04f : 0.5f, m.on ? 0.05f : 0.55f, 1);
            row += ROW;
        }
        for (String s : settings) {
            text(s, x + 16, row + 3);
            text("- dx | sx +", x + PANEL_W - 116, row + 3);
            row += ROW;
        }
        float[] c = COLORS[color];
        rect(x + 230, row - ROW + 6, 14, 12, c[0], c[1], c[2], 1);
        String mods = System.getProperty("onyx.mods", "");
        int count = mods.isEmpty() ? 0 : mods.split(";").length;
        text("Mod nella cartella: " + count + "  |  trascina l'HUD", x + 12, row + 6);
    }

    private static void createFont() {
        BufferedImage image = new BufferedImage(256, 512, BufferedImage.TYPE_INT_ARGB);
        Graphics2D g = image.createGraphics();
        g.setFont(new Font(Font.MONOSPACED, Font.BOLD, 15));
        g.setRenderingHint(java.awt.RenderingHints.KEY_TEXT_ANTIALIASING, java.awt.RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
        for (int i = 0; i < 224; i++) g.drawString(String.valueOf((char) (i + 32)), (i % 16) * 16 + 2, (i / 16) * 32 + 20);
        g.dispose();
        // Celle 16x32 in una texture 256x512 (16 colonne, 16 righe).
        ByteBuffer data = BufferUtils.createByteBuffer(256 * 512 * 4);
        for (int y = 0; y < 512; y++) {
            for (int x = 0; x < 256; x++) data.put((byte) -1).put((byte) -1).put((byte) -1).put((byte) (image.getRGB(x, y) >>> 24));
        }
        data.flip();
        int previous = GL11.glGetInteger(GL11.GL_TEXTURE_BINDING_2D);
        int align = GL11.glGetInteger(GL11.GL_UNPACK_ALIGNMENT), row = GL11.glGetInteger(GL11.GL_UNPACK_ROW_LENGTH);
        font = GL11.glGenTextures();
        GL11.glBindTexture(GL11.GL_TEXTURE_2D, font);
        GL11.glPixelStorei(GL11.GL_UNPACK_ALIGNMENT, 4);
        GL11.glPixelStorei(GL11.GL_UNPACK_ROW_LENGTH, 0);
        GL11.glTexParameteri(GL11.GL_TEXTURE_2D, GL11.GL_TEXTURE_MIN_FILTER, GL11.GL_LINEAR);
        GL11.glTexParameteri(GL11.GL_TEXTURE_2D, GL11.GL_TEXTURE_MAG_FILTER, GL11.GL_LINEAR);
        GL11.glTexImage2D(GL11.GL_TEXTURE_2D, 0, GL11.GL_RGBA8, 256, 512, 0, GL11.GL_RGBA, GL11.GL_UNSIGNED_BYTE, data);
        GL11.glPixelStorei(GL11.GL_UNPACK_ALIGNMENT, align);
        GL11.glPixelStorei(GL11.GL_UNPACK_ROW_LENGTH, row);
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
        }
        color = clamp(number(p, "color", color), 0, COLORS.length - 1);
        outlineWidth = clamp(number(p, "outlineWidth", outlineWidth), 1, 8);
        zoom = clamp(number(p, "zoom", zoom), 2, 10);
        cross = clamp(number(p, "cross", cross), 2, 20);
        scale = clamp(number(p, "scale", scale), 60, 200);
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
        }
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
