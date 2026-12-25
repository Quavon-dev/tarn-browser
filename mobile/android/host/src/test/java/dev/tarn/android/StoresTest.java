// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.util.Set;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

public class StoresTest {
    @Rule public final TemporaryFolder temp = new TemporaryFolder();

    @Test
    public void theStoresDueForDeletionAreReadBackAndTheEmptyListGoes() throws Exception {
        File file = new File(temp.getRoot(), "wipe-pending");
        assertEquals(Set.of(), Stores.pending(file));
        Stores.savePending(file, Set.of("tarn-a"));
        Stores.savePending(file, Set.of("tarn-a", "tarn-b"));
        assertEquals(Set.of("tarn-a", "tarn-b"), Stores.pending(file));
        assertArrayEquals("no other file is left", new String[] {"wipe-pending"}, temp.getRoot().list());
        Stores.savePending(file, Set.of());
        assertFalse(file.exists());
    }

    @Test
    public void aListThatCannotBeReadIsNotTakenForAnEmptyOne() throws Exception {
        File file = temp.newFile("wipe-pending");
        Files.write(file.toPath(), new byte[] {(byte) 0xff});
        assertThrows(IOException.class, () -> Stores.pending(file));
    }

    @Test
    public void aListThatCannotBeSavedStaysAsItWas() throws Exception {
        File file = new File(temp.getRoot(), "wipe-pending");
        Stores.savePending(file, Set.of("tarn-a"));
        assertTrue(new File(temp.getRoot(), "wipe-pending.new").mkdir());
        assertThrows(IOException.class, () -> Stores.savePending(file, Set.of("tarn-b")));
        assertEquals(Set.of("tarn-a"), Stores.pending(file));
    }
}
