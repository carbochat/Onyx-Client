package dev.onyx;

import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.security.ProtectionDomain;
import jdk.internal.org.objectweb.asm.*;

/** Aggancia LWJGL 2: non dipende da mappings, loader o mod. */
public final class Agent implements ClassFileTransformer, Opcodes {
    private static final String HOOK = "dev/onyx/Overlay";

    public static void premain(String args, Instrumentation inst) {
        inst.addTransformer(new Agent());
    }

    @Override
    public byte[] transform(ClassLoader loader, String name, Class<?> redefined, ProtectionDomain domain, byte[] bytes) {
        if (name == null || !(name.equals("org/lwjgl/opengl/Display") || name.equals("org/lwjgl/opengl/GL11")
                || name.equals("org/lwjgl/input/Keyboard") || name.equals("org/lwjgl/input/Mouse")
                || name.equals("org/lwjgl/util/glu/Project"))) {
            return null;
        }
        try {
            ClassReader reader = new ClassReader(bytes);
            ClassWriter writer = new ClassWriter(reader, ClassWriter.COMPUTE_MAXS);
            reader.accept(new ClassVisitor(ASM5, writer) {
                @Override
                public MethodVisitor visitMethod(int access, String method, String desc, String sig, String[] ex) {
                    MethodVisitor mv = super.visitMethod(access, method, desc, sig, ex);
                    return patch(name.substring(name.lastIndexOf('/') + 1) + "." + method + desc, mv);
                }
            }, 0);
            System.out.println("[Onyx] agganciata " + name);
            return writer.toByteArray();
        } catch (Throwable t) {
            System.out.println("[Onyx] aggancio fallito " + name + ": " + t);
            return null;
        }
    }

    private static MethodVisitor patch(String key, final MethodVisitor mv) {
        switch (key) {
            case "Display.update(Z)V":
                return entry(mv, () -> mv.visitMethodInsn(INVOKESTATIC, HOOK, "frame", "()V", false));
            case "Project.gluPerspective(FFFF)V":
                return entry(mv, () -> {
                    mv.visitVarInsn(FLOAD, 0);
                    mv.visitMethodInsn(INVOKESTATIC, HOOK, "fov", "(F)F", false);
                    mv.visitVarInsn(FSTORE, 0);
                });
            case "GL11.glVertexPointer(IIILjava/nio/ByteBuffer;)V":
                return entry(mv, () -> {
                    for (int i = 0; i < 3; i++) mv.visitVarInsn(ILOAD, i);
                    mv.visitVarInsn(ALOAD, 3);
                    mv.visitMethodInsn(INVOKESTATIC, HOOK, "vertexPointer", "(IIILjava/nio/ByteBuffer;)V", false);
                });
            case "GL11.glDrawArrays(III)V":
                return entry(mv, () -> {
                    Label go = new Label();
                    for (int i = 0; i < 3; i++) mv.visitVarInsn(ILOAD, i);
                    mv.visitMethodInsn(INVOKESTATIC, HOOK, "drawArrays", "(III)Z", false);
                    mv.visitJumpInsn(IFEQ, go);
                    mv.visitInsn(RETURN);
                    mv.visitLabel(go);
                    mv.visitFrame(F_SAME, 0, null, 0, null);
                    mv.visitInsn(NOP);
                });
            case "GL11.glLineWidth(F)V":
                return entry(mv, () -> {
                    mv.visitVarInsn(FLOAD, 0);
                    mv.visitMethodInsn(INVOKESTATIC, HOOK, "lineWidth", "(F)F", false);
                    mv.visitVarInsn(FSTORE, 0);
                });
            case "GL11.glTexSubImage2D(IIIIIIIILjava/nio/IntBuffer;)V":
                return entry(mv, () -> {
                    for (int i = 1; i <= 5; i++) mv.visitVarInsn(ILOAD, i);
                    mv.visitVarInsn(ALOAD, 8);
                    mv.visitMethodInsn(INVOKESTATIC, HOOK, "lightmap", "(IIIIILjava/nio/IntBuffer;)V", false);
                });
            case "Keyboard.next()Z":
            case "Mouse.next()Z":
                return block(mv, IRETURN);
            case "Mouse.getDX()I":
                return block(result(mv, "mouseX"), IRETURN);
            case "Mouse.getDY()I":
                return block(result(mv, "mouseY"), IRETURN);
            case "GL11.glTexEnv(IILjava/nio/FloatBuffer;)V":
                return entry(mv, () -> {
                    mv.visitVarInsn(ILOAD, 0);
                    mv.visitVarInsn(ILOAD, 1);
                    mv.visitVarInsn(ALOAD, 2);
                    mv.visitMethodInsn(INVOKESTATIC, HOOK, "texEnv", "(IILjava/nio/FloatBuffer;)V", false);
                });
            case "Keyboard.getEventKeyState()Z":
                return new MethodVisitor(ASM5, mv) {
                    @Override
                    public void visitInsn(int opcode) {
                        if (opcode == IRETURN) super.visitMethodInsn(INVOKESTATIC, HOOK, "keyState", "(Z)Z", false);
                        super.visitInsn(opcode);
                    }
                };
            default:
                return mv;
        }
    }

    /** Passa il valore restituito attraverso un metodo dell'overlay. */
    private static MethodVisitor result(MethodVisitor mv, final String hook) {
        return new MethodVisitor(ASM5, mv) {
            @Override
            public void visitInsn(int opcode) {
                if (opcode == IRETURN) super.visitMethodInsn(INVOKESTATIC, HOOK, hook, "(I)I", false);
                super.visitInsn(opcode);
            }
        };
    }

    private static MethodVisitor entry(MethodVisitor mv, final Runnable code) {
        return new MethodVisitor(ASM5, mv) {
            @Override
            public void visitCode() {
                super.visitCode();
                code.run();
            }
        };
    }

    /** Con il menu aperto il gioco non riceve input. */
    private static MethodVisitor block(final MethodVisitor mv, final int ret) {
        return entry(mv, () -> {
            Label go = new Label();
            mv.visitMethodInsn(INVOKESTATIC, HOOK, "blocked", "()Z", false);
            mv.visitJumpInsn(IFEQ, go);
            mv.visitInsn(ICONST_0);
            mv.visitInsn(ret);
            mv.visitLabel(go);
            mv.visitFrame(F_SAME, 0, null, 0, null);
            mv.visitInsn(NOP);
        });
    }
}
