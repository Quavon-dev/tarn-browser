// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.cards

import android.app.Activity
import android.app.Instrumentation
import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import dev.tarn.android.BrowserActivity
import dev.tarn.android.PagesTest
import dev.tarn.android.PrivateSpaceTest
import dev.tarn.android.phone.PhoneTest
import dev.tarn.android.tablet.TabletTest
import org.junit.runner.Description
import org.junit.runner.JUnitCore
import org.junit.runner.Request
import org.junit.runner.notification.Failure
import org.junit.runner.notification.RunListener

class Runner : Instrumentation() {
    override fun onCreate(arguments: Bundle?) {
        super.onCreate(arguments)
        instance = this
        start()
    }

    override fun onStart() {
        super.onStart()
        val tests = Request.classes(TabletTest::class.java, CardsTest::class.java, PagesTest::class.java, PhoneTest::class.java, PrivateSpaceTest::class.java)
        val core = JUnitCore()
        var at = 0
        var failure: Failure? = null
        fun report(code: Int, test: Description, trace: String?) = sendStatus(code, Bundle().apply {
            putString("id", "Runner")
            putString("class", test.className)
            putString("test", test.methodName)
            putInt("numtests", tests.runner.testCount())
            putInt("current", at)
            trace?.let { putString("stack", it) }
        })
        core.addListener(object : RunListener() {
            override fun testStarted(test: Description) {
                at++
                failure = null
                report(1, test, null)
            }

            override fun testFailure(failed: Failure) {
                failure = failed
            }

            override fun testFinished(test: Description) = report(if (failure == null) 0 else -2, test, failure?.trace)
        })
        val result = core.run(tests)
        val stream = "\nOK: ${result.runCount - result.failureCount} of ${result.runCount}\n"
        finish(Activity.RESULT_OK, Bundle().apply { putString("stream", stream) })
    }

    companion object {
        lateinit var instance: Runner

        val activity by lazy {
            val intent = Intent(instance.targetContext, BrowserActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            instance.startActivitySync(intent) as ComponentActivity
        }
    }
}
