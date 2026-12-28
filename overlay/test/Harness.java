import java.nio.*;
import org.lwjgl.BufferUtils;
import org.lwjgl.input.*;
import org.lwjgl.opengl.*;
import org.lwjgl.util.glu.Project;

/** Imita le chiamate LWJGL di Minecraft 1.8.9 per provare l'overlay senza il gioco. */
public class Harness {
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
                if (Keyboard.getEventKeyState()) events++;
                else if (Keyboard.getEventKey() == Keyboard.KEY_LCONTROL) System.out.println("rilascio ctrl visto");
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
            if (System.currentTimeMillis() - last > 500) {
                last = System.currentTimeMillis();
                System.out.printf("t=%d eventi=%d grab=%b luce=%08x linea=%.0f fov=%.2f%n",
                        (last - start) / 1000, events, Mouse.isGrabbed(), back.get(0), lineWidth, m.get(5));
            }
            Display.update();
            Display.sync(60);
        }
        Display.destroy();
    }
}
