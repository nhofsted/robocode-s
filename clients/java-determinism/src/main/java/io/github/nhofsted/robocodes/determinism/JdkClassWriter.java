// SPDX-License-Identifier: EPL-2.0
package io.github.nhofsted.robocodes.determinism;

import java.io.IOException;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.List;

import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.Opcodes;

/**
 * A {@link ClassWriter} that computes frames for the JDK (and other) classes the agent patches
 * without loading any class: the common superclass of two types comes from their class files,
 * read as resources ({@code ClassLoader.getSystemResourceAsStream}, which defines nothing), and
 * their superclass chains. ASM's own {@code getCommonSuperClass} loads both classes, which a
 * transform inside {@code java.base} must not do.
 *
 * <p>Answering {@code java/lang/Object} for every pair, as the agent did before, is only right
 * while no patched method merges two class types at a branch: Java 25's
 * {@code HashMap.merge} merges two {@code HashMap$Node} types, and {@code Object} there makes
 * the class fail verification (ADR 0033).
 */
final class JdkClassWriter extends ClassWriter {
    JdkClassWriter(ClassReader reader) {
        super(reader, ClassWriter.COMPUTE_FRAMES | ClassWriter.COMPUTE_MAXS);
    }

    @Override
    protected String getCommonSuperClass(String type1, String type2) {
        return commonSuperClass(type1, type2);
    }

    /**
     * The nearest class both types extend; {@code java/lang/Object} if either is an interface
     * (as ASM answers) or a class file can't be read.
     */
    static String commonSuperClass(String type1, String type2) {
        List<String> chain1 = superChain(type1);
        List<String> chain2 = superChain(type2);
        if (chain1 == null || chain2 == null) {
            return "java/lang/Object";
        }
        for (String type : chain1) {
            if (chain2.contains(type)) {
                return type;
            }
        }
        return "java/lang/Object";
    }

    /** The type and its superclasses up to {@code java/lang/Object}; null for an interface or an unreadable class. */
    private static List<String> superChain(String type) {
        List<String> chain = new ArrayList<>();
        String current = type;
        while (current != null) {
            chain.add(current);
            if (current.equals("java/lang/Object")) {
                return chain;
            }
            ClassReader reader = read(current);
            if (reader == null || (reader.getAccess() & Opcodes.ACC_INTERFACE) != 0) {
                return null;
            }
            current = reader.getSuperName();
        }
        return chain;
    }

    private static ClassReader read(String type) {
        try (InputStream in = ClassLoader.getSystemResourceAsStream(type + ".class")) {
            return in == null ? null : new ClassReader(in);
        } catch (IOException e) {
            return null;
        }
    }
}
