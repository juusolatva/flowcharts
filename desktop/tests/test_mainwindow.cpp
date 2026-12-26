#include "graphview.h"
#include "mainwindow.h"
#include "sourceview.h"

#include <QAction>
#include <QApplication>
#include <QDockWidget>
#include <QFileDialog>
#include <QInputDialog>
#include <QLabel>
#include <QLineEdit>
#include <QPlainTextEdit>
#include <QScopeGuard>
#include <QStatusBar>
#include <QTemporaryDir>
#include <QtTest>

#include <limits>

using namespace flowcharts;

namespace {
QString fakeEngine() {
    return QCoreApplication::applicationDirPath() + "/fake-engine";
}

QLabel *engineStatus(const MainWindow &window) {
    return window.findChild<QLabel *>("engineStatus");
}

// Samples the engine status for the given time and reports whether it ever read "Working…".
bool showedWorking(const MainWindow &window, int milliseconds) {
    QElapsedTimer timer;
    timer.start();
    while (timer.elapsed() < milliseconds) {
        if (engineStatus(window)->text() == QString("Working…"))
            return true;
        QTest::qWait(10);
    }
    return false;
}
} // namespace

class MainWindowTest : public QObject {
    Q_OBJECT
private slots:
    void backgroundRefreshDoesNotFlickerStatus() {
        MainWindow window(fakeEngine(), {"--refresh-delay=150"});
        window.show();
        window.openPaths({"/project"});
        QTRY_COMPARE(engineStatus(window)->text(), QString("Ready"));
        QVERIFY(!showedWorking(window, 2500));
    }
    void longWorkStillShowsWorking() {
        MainWindow window(fakeEngine(), {"--refresh-delay=1500"});
        window.show();
        window.openPaths({"/project"});
        QTRY_COMPARE(engineStatus(window)->text(), QString("Ready"));
        QVERIFY(showedWorking(window, 3000));
        QTRY_COMPARE_WITH_TIMEOUT(engineStatus(window)->text(), QString("Ready"), 3000);
    }
    void refreshFailureOfPreviousWorkspaceIsIgnored() {
        MainWindow window(fakeEngine(), {"--refresh-delay=1000", "--refresh-fails"});
        window.show();
        window.openPaths({"/old"});
        QTRY_COMPARE(engineStatus(window)->text(), QString("Ready"));
        // A refresh of the current workspace that fails is reported.
        QTRY_VERIFY_WITH_TIMEOUT(window.statusBar()->currentMessage().contains("refresh failed"),
                                 5000);
        window.statusBar()->clearMessage();
        // Reopen while the next refresh is still in flight; its failure is about /old.
        QVERIFY(showedWorking(window, 3000));
        window.openPaths({"/new"});
        QTRY_COMPARE_WITH_TIMEOUT(engineStatus(window)->text(), QString("Ready"), 3000);
        QVERIFY(!window.statusBar()->currentMessage().contains("refresh failed"));
    }
    void diagnosticsDockClosesWhenProblemsAreResolved() {
        MainWindow window(fakeEngine(), {"--diagnostics-once"});
        window.show();
        const auto *dock = window.findChild<QDockWidget *>("diagnosticsDock");
        const auto *text = dock->findChild<QPlainTextEdit *>();
        window.openPaths({"/project"});
        QTRY_VERIFY(dock->isVisible());
        QCOMPARE(text->toPlainText(), QString("problem"));
        window.openPaths({"/project"});
        QTRY_VERIFY(!dock->isVisible());
        QVERIFY(text->toPlainText().isEmpty());
    }
    void repeatedRefreshFailureIsReportedOnce() {
        MainWindow window(fakeEngine(), {"--refresh-fails"});
        window.show();
        auto *dock = window.findChild<QDockWidget *>("diagnosticsDock");
        const auto *text = dock->findChild<QPlainTextEdit *>();
        window.openPaths({"/project"});
        QTRY_VERIFY_WITH_TIMEOUT(text->toPlainText().contains("refresh failed"), 5000);
        dock->hide();
        QTest::qWait(2500);
        QCOMPARE(text->toPlainText().count("refresh failed"), 1);
        QVERIFY(!dock->isVisible());
    }
    void restartedEngineKeepsItsWorkingDirectory() {
        QTemporaryDir directory;
        QVERIFY(directory.isValid());
        MainWindow window(fakeEngine(), {"--report-cwd"}, directory.path());
        const auto *text =
            window.findChild<QDockWidget *>("diagnosticsDock")->findChild<QPlainTextEdit *>();
        window.openPaths({"/project"});
        QTRY_VERIFY(!text->toPlainText().isEmpty());
        const auto first = text->toPlainText().split('\n');
        QCOMPARE(first.size(), 2);
        QCOMPARE(QDir(first[0]).canonicalPath(), QDir(directory.path()).canonicalPath());
        int restarts = 0;
        for (auto *action : window.findChildren<QAction *>()) {
            if (action->text() == "Restart analysis &engine") {
                action->trigger();
                ++restarts;
            }
        }
        QCOMPARE(restarts, 1);
        // The restart clears the diagnostics until the new process reports its id.
        QTRY_VERIFY(text->toPlainText().split('\n').value(1, first[1]) != first[1]);
        QCOMPARE(text->toPlainText().split('\n')[0], first[0]);
    }
    void statusLabelsShowSourceTextLiterally() {
        // Node titles come from source code; a label like "<b>x</b>" must not become markup.
        MainWindow window(fakeEngine(), {});
        for (const auto *name : {"selection", "engineStatus"}) {
            const auto *label = window.findChild<QLabel *>(name);
            QVERIFY(label);
            QCOMPARE(label->textFormat(), Qt::PlainText);
        }
    }
    void openSendsChartSettingsAndTheMenuReopensWithChanges() {
        MainWindow window(fakeEngine(), {"--report-open"});
        window.show();
        const auto *text =
            window.findChild<QDockWidget *>("diagnosticsDock")->findChild<QPlainTextEdit *>();
        ChartSettings settings;
        settings.variables = true;
        settings.exclude = {"tests/"};
        window.setChartSettings(settings);
        QVERIFY(text->toPlainText().isEmpty()); // nothing is open yet
        window.openPaths({"/project"});
        QTRY_VERIFY(text->toPlainText().contains(R"("show_variables":true)"));
        QVERIFY(text->toPlainText().contains(R"("exclude":["tests/"])"));
        QVERIFY(text->toPlainText().contains(R"("paths":[)"));
        QMap<QString, QAction *> actions;
        for (auto *action : window.findChildren<QAction *>())
            actions[action->objectName()] = action;
        QVERIFY(actions["showVariables"]->isChecked());
        QVERIFY(actions["showParameters"]->isChecked());
        QVERIFY(actions["showReturns"]->isChecked());
        QVERIFY(actions["showModule"]->isChecked());
        QVERIFY(actions.contains("maxLabelLength"));
        actions["showModule"]->trigger();
        QTRY_VERIFY(text->toPlainText().contains(R"("show_module":false)"));
        QVERIFY(text->toPlainText().contains(R"("show_variables":true)"));
        QVERIFY(text->toPlainText().contains(R"("exclude":["tests/"])"));
        QVERIFY(!window.chartSettings().moduleChart);
        // Settings given in code update the menu too.
        settings.returns = false;
        window.setChartSettings(settings);
        QVERIFY(!actions["showReturns"]->isChecked());
        QVERIFY(actions["showModule"]->isChecked());
        QTRY_VERIFY(text->toPlainText().contains(R"("show_returns":false)"));
    }
    void failedReopenAnalysesAgainWithTheChartOptionsOnScreen() {
        // The second open fails; the others succeed.
        MainWindow window(fakeEngine(), {"--report-open", "--open-fails-at=2"});
        window.show();
        const auto *text =
            window.findChild<QDockWidget *>("diagnosticsDock")->findChild<QPlainTextEdit *>();
        window.openPaths({"/project"});
        QTRY_VERIFY(text->toPlainText().contains("generation 1: "));
        auto *moduleAction = window.findChild<QAction *>("showModule");
        QVERIFY(moduleAction);
        moduleAction->trigger();
        QVERIFY(!window.chartSettings().moduleChart);
        // An earlier open may have changed the engine before this one failed, so the window
        // asks for the settings on screen again and the menu shows them.
        QTRY_VERIFY(text->toPlainText().contains("generation 2: "));
        QVERIFY(text->toPlainText().contains(R"("show_module":true)"));
        QVERIFY(window.chartSettings().moduleChart);
        QVERIFY(moduleAction->isChecked());
    }
    void failedRetryDoesNotRetryAgain() {
        // The reopen and its retry fail; a third open would succeed.
        MainWindow window(fakeEngine(),
                          {"--report-open", "--open-fails-at=2", "--open-fails-at=3"});
        window.show();
        const auto *text =
            window.findChild<QDockWidget *>("diagnosticsDock")->findChild<QPlainTextEdit *>();
        window.openPaths({"/project"});
        QTRY_VERIFY(text->toPlainText().contains("generation 1: "));
        window.findChild<QAction *>("showModule")->trigger();
        QTRY_COMPARE(text->toPlainText().count("open failed"), 2);
        QTest::qWait(300);
        QVERIFY(!text->toPlainText().contains("generation 2: "));
        QVERIFY(window.chartSettings().moduleChart);
    }
    void failedFirstOpenKeepsTheRequestedChartOptions() {
        MainWindow window(fakeEngine(), {"--open-fails"});
        ChartSettings settings;
        settings.variables = true;
        window.setChartSettings(settings);
        window.openPaths({"/project"});
        const auto *text =
            window.findChild<QDockWidget *>("diagnosticsDock")->findChild<QPlainTextEdit *>();
        QTRY_VERIFY(text->toPlainText().contains("open failed"));
        QVERIFY(window.chartSettings().variables);
    }
    void maxLabelDialogReopensOnlyWithANewLength() {
        MainWindow window(fakeEngine(), {"--report-open"});
        window.show();
        const auto *text =
            window.findChild<QDockWidget *>("diagnosticsDock")->findChild<QPlainTextEdit *>();
        window.openPaths({"/project"});
        QTRY_VERIFY(text->toPlainText().contains(R"("max_label_length":60)"));
        auto *action = window.findChild<QAction *>("maxLabelLength");
        if (!action)
            QFAIL("no max label length action");
        QVERIFY(action->text().contains("(60)"));
        // Answers the modal dialog the action opens.
        const auto answer = [](bool accept, int value) {
            QTimer::singleShot(0, [accept, value] {
                auto *dialog = qobject_cast<QInputDialog *>(QApplication::activeModalWidget());
                QVERIFY(dialog);
                dialog->setIntValue(value);
                accept ? dialog->accept() : dialog->reject();
            });
        };
        // The dialog can show and keep any length the command line accepts.
        ChartSettings settings;
        settings.maxLabel = 200000;
        window.setChartSettings(settings);
        int shown = 0;
        int maximum = 0;
        QTimer::singleShot(0, [&shown, &maximum] {
            if (auto *dialog = qobject_cast<QInputDialog *>(QApplication::activeModalWidget())) {
                shown = dialog->intValue();
                maximum = dialog->intMaximum();
                dialog->reject();
            }
        });
        action->trigger();
        QCOMPARE(shown, 200000);
        QCOMPARE(maximum, std::numeric_limits<int>::max());
        settings.maxLabel = 60;
        window.setChartSettings(settings);
        answer(false, 25);
        action->trigger();
        QCOMPARE(window.chartSettings().maxLabel, 60);
        answer(true, 25);
        action->trigger();
        QCOMPARE(window.chartSettings().maxLabel, 25);
        QVERIFY(action->text().contains("(25)"));
        QTRY_VERIFY(text->toPlainText().contains(R"("max_label_length":25)"));
    }
    void slashFocusesTheSearchOutsideTextFields() {
        MainWindow window(fakeEngine(), {});
        window.show();
        QVERIFY(QTest::qWaitForWindowActive(&window));
        auto *search = window.findChild<QLineEdit *>();
        auto *source = window.findChild<SourceView *>();
        auto *graph = window.findChild<GraphView *>();
        QVERIFY(search && source && graph);
        search->setText("old");
        source->setFocus();
        QTest::keyClick(source, Qt::Key_Slash);
        QTRY_VERIFY(search->hasFocus());
        QCOMPARE(search->selectedText(), QString("old"));
        QTest::keyClick(search, Qt::Key_Slash); // typed, as any other character
        QCOMPARE(search->text(), QString("/"));
        graph->setFocus();
        QTest::keyClick(graph, Qt::Key_Slash);
        QTRY_VERIFY(search->hasFocus());
        // Layouts that type "/" with Shift (Shift+7 on Nordic keyboards) report Shift with it.
        source->setFocus();
        QTest::keyClick(source, Qt::Key_Slash, Qt::ShiftModifier);
        QTRY_VERIFY(search->hasFocus());
        graph->setFocus();
        QTest::keySequence(graph, QKeySequence::Find);
        QTRY_VERIFY(search->hasFocus());
    }
    void failedOpenReplacesAnalysingPlaceholder() {
        MainWindow window(fakeEngine(), {"--open-fails"});
        window.show();
        const auto *graph = window.findChild<GraphView *>();
        window.openPaths({"/project"});
        QTRY_VERIFY(graph->message().contains("open failed"));
    }
    void openFilesDialogOffersPythonAndGoFilters() {
        const bool wasNonNative = QApplication::testAttribute(Qt::AA_DontUseNativeDialogs);
        QApplication::setAttribute(Qt::AA_DontUseNativeDialogs, true);
        const auto restore = qScopeGuard([wasNonNative] {
            QApplication::setAttribute(Qt::AA_DontUseNativeDialogs, wasNonNative);
        });
        MainWindow window(fakeEngine(), {});
        window.show();
        QAction *openAction = nullptr;
        for (auto *action : window.findChildren<QAction *>()) {
            if (action->text() == "Open &files…")
                openAction = action;
        }
        QVERIFY(openAction);
        QStringList filters;
        QTimer::singleShot(0, [&filters] {
            if (auto *dialog = qobject_cast<QFileDialog *>(QApplication::activeModalWidget())) {
                filters = dialog->nameFilters();
                dialog->reject();
            }
        });
        openAction->trigger();
        QCOMPARE(filters, (QStringList{"Source files (*.py *.go)", "Python (*.py)", "Go (*.go)",
                                       "All files (*)"}));
    }
};
QTEST_MAIN(MainWindowTest)
#include "test_mainwindow.moc"
