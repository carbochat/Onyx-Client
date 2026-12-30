import java.nio.*;
import org.lwjgl.BufferUtils;
import org.lwjgl.input.*;
import org.lwjgl.opengl.*;
import org.lwjgl.util.glu.Project;

/** Imita le chiamate LWJGL di Minecraft 1.8.9 per provare l'overlay senza il gioco. */
public class Harness {
    private static final ByteBuffer quad = BufferUtils.createByteBuffer(48);

    /** Come Gui.drawRect di 1.8.9: colore corrente, array di vertici e glDrawArrays. */
    static void drawRect(float x0, float y0, float x1, float y1, float r, float a) {
        quad.clear();
        for (float[] v : new float[][] {{x0, y1}, {x1, y1}, {x1, y0}, {x0, y0}}) quad.putFloat(v[0]).putFloat(v[1]).putFloat(0);
        quad.flip();
        GL11.glColor4f(r, r, r, a);
        GL11.glVertexPointer(3, GL11.GL_FLOAT, 12, quad);
        GL11.glEnableClientState(GL11.GL_VERTEX_ARRAY);
        GL11.glDrawArrays(GL11.GL_QUADS, 0, 4);
        GL11.glDisableClientState(GL11.GL_VERTEX_ARRAY);
    }

    static void gameGui() {
        GL11.glMatrixMode(GL11.GL_PROJECTION);
        GL11.glLoadIdentity();
        GL11.glOrtho(0, 427, 240, 0, 1000, 3000);
        GL11.glMatrixMode(GL11.GL_MODELVIEW);
        GL11.glLoadIdentity();
        GL11.glTranslatef(0, 0, -2000);
        GL11.glDisable(GL11.GL_TEXTURE_2D);
        GL11.glEnable(GL11.GL_BLEND);
        GL11.glBlendFunc(GL11.GL_SRC_ALPHA, GL11.GL_ONE_MINUS_SRC_ALPHA);
        drawRect(367, 90, 426, 99, 0, 96 / 255f);
        for (int i = 0; i < 6; i++) drawRect(367, 99 + i * 9, 426, 108 + i * 9, 0, 80 / 255f);
        drawRect(133, 10, 293, 60, 0, 128 / 255f);
        for (int i = 0; i < 4; i++) drawRect(137, 14 + i * 11, 289, 23 + i * 11, 1, 32 / 255f);
        GL11.glPushMatrix();
        GL11.glTranslatef(2, 200, 0);
        for (int i = 0; i < 3; i++) drawRect(-2, -9 - i * 9, 180, -i * 9, 0, 127 / 255f);
        GL11.glPopMatrix();
    }

    public static void main(String[] args) throws Exception {
        Display.setDisplayMode(new DisplayMode(854, 480));
        Display.create();
        Mouse.setGrabbed(true);
        int light = GL11.glGenTextures();
        GL11.glBindTexture(GL11.GL_TEXTURE_2D, light);
        GL11.glTexImage2D(GL11.GL_TEXTURE_2D, 0, GL11.GL_RGBA8, 16, 16, 0, GL12.GL_BGRA, GL12.GL_UNSIGNED_INT_8_8_8_8_REV, (IntBuffer) null);
        int events = 0;
        long start = System.currentTimeMillis(), last = 0;
        while (System.currentTimeMillis() - start < Long.parseLong(args[0])) {
            while (Keyboard.next()) {
                System.out.println("tasto " + Keyboard.getEventKey() + " premuto=" + Keyboard.getEventKeyState() + " grab=" + Mouse.isGrabbed());
                if (Keyboard.getEventKeyState()) events++;
                else if (Keyboard.getEventKey() == Keyboard.KEY_LCONTROL) System.out.println("rilascio ctrl visto");
                else if (Keyboard.getEventKey() == Keyboard.KEY_LSHIFT) System.out.println("rilascio shift visto");
            }
            while (Mouse.next()) if (Mouse.getEventButtonState()) events++;
            GL11.glClearColor(0.25f, 0.45f, 0.65f, 1);
            GL11.glClear(GL11.GL_COLOR_BUFFER_BIT);
            GL11.glMatrixMode(GL11.GL_PROJECTION);
            GL11.glLoadIdentity();
            Project.gluPerspective(70, 854f / 480, 0.05f, 100);
            FloatBuffer m = BufferUtils.createFloatBuffer(16);
            GL11.glGetFloat(GL11.GL_PROJECTION_MATRIX, m);
            GL11.glLoadIdentity();
            GL11.glMatrixMode(GL11.GL_MODELVIEW);
            GL11.glBindTexture(GL11.GL_TEXTURE_2D, light);
            IntBuffer px = BufferUtils.createIntBuffer(256);
            for (int i = 0; i < 256; i++) px.put(i, 0xff101010);
            GL11.glTexSubImage2D(GL11.GL_TEXTURE_2D, 0, 0, 0, 16, 16, GL12.GL_BGRA, GL12.GL_UNSIGNED_INT_8_8_8_8_REV, px);
            IntBuffer back = BufferUtils.createIntBuffer(256);
            GL11.glGetTexImage(GL11.GL_TEXTURE_2D, 0, GL12.GL_BGRA, GL12.GL_UNSIGNED_INT_8_8_8_8_REV, back);
            GL11.glColor4f(0, 0, 0, 0.4f);
            GL11.glLineWidth(2.0f);
            float lineWidth = GL11.glGetFloat(GL11.GL_LINE_WIDTH);
            gameGui();
            FloatBuffer hurt = BufferUtils.createFloatBuffer(4);
            hurt.put(1).put(0).put(0).put(0.3f).flip();
            GL11.glTexEnv(GL11.GL_TEXTURE_ENV, GL11.GL_TEXTURE_ENV_COLOR, hurt);
            if (System.currentTimeMillis() - last > 500) {
                last = System.currentTimeMillis();
                System.out.printf("t=%d eventi=%d grab=%b luce=%08x linea=%.0f fov=%.2f%n",
                        (last - start) / 1000, events, Mouse.isGrabbed(), back.get(0), lineWidth, m.get(5));
                System.out.printf("colpo=%.1f,%.1f,%.1f%n", hurt.get(0), hurt.get(1), hurt.get(2));
            }
            Display.update();
            Display.sync(60);
        }
        Display.destroy();
    }
}
