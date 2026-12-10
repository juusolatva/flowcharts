#include "browserfixtures.h"
#include "chartbrowser.h"

#include <QLineEdit>
#include <QSignalSpy>
#include <QTreeView>
#include <QtTest>

using namespace flowcharts;
using namespace flowcharts::testing;

class ChartSearchTest : public QObject {
    Q_OBJECT
private slots:
    void filteringDoesNotNavigateOrPreventExplicitSelection() {
        const QJsonArray functions{QJsonObject{{"qualname", "f"}}, QJsonObject{{"qualname", "g"}}};
        Workspace workspace;
        QString error;
        QVERIFY(workspace.setSnapshot(
            {{"generation", 1},
             {"entries",
              QJsonArray{QJsonObject{
                  {"source", "/a.py"}, {"key", "a"}, {"doc", 0}, {"functions", functions}}}},
             {"documents",
              QJsonArray{QJsonObject{{"source_text", ""},
                                     {"document", QJsonObject{{"schema_version", 3},
                                                              {"source", "/a.py"},
                                                              {"functions", functions}}}}}}},
            error));
        ChartBrowser browser;
        browser.setWorkspace(workspace);
        auto *search = browser.findChild<QLineEdit *>();
        auto *tree = browser.findChild<QTreeView *>();
        QSignalSpy charts(&browser, &ChartBrowser::chartSelected);
        QSignalSpy files(&browser, &ChartBrowser::fileSelected);
        browser.selectChart({});
        search->setText("f");
        QVERIFY(charts.isEmpty());
        QVERIFY(files.isEmpty());
        browser.selectChart({0, "f"});
        search->setText("g");
        QVERIFY(charts.isEmpty());
        QVERIFY(files.isEmpty());
        QVERIFY(!tree->currentIndex().isValid());
        const auto file = tree->model()->index(1, 0);
        const auto function = tree->model()->index(0, 0, file);
        QCOMPARE(function.data().toString(), QString("g"));
        tree->setCurrentIndex(function);
        QCOMPARE(charts.size(), 1);
        QCOMPARE(charts[0][1].toString(), QString("g"));
        search->clear();
        QCOMPARE(charts.size(), 1);
        QVERIFY(files.isEmpty());
        QCOMPARE(tree->currentIndex().data().toString(), QString("g"));
    }
    void whitespaceSearchKeepsCollapsedRows() {
        const QJsonArray functions{QJsonObject{{"qualname", "f"}, {"line", 1}}};
        ChartBrowser browser;
        browser.show();
        browser.setWorkspace(browserWorkspace({browserEntry("pkg/a", "/pkg/a.py", 0, functions)}));
        auto *tree = browser.findChild<QTreeView *>();
        const auto pkg = [tree] { return child(tree->model(), {}, "pkg"); };
        tree->collapse(pkg());
        browser.findChild<QLineEdit *>()->setText("   ");
        QVERIFY(!tree->isExpanded(pkg()));
        tree->expand(pkg());
        browser.findChild<QLineEdit *>()->clear();
        QVERIFY(tree->isExpanded(pkg()));
    }
    void searchKeysMoveTheHighlightOverChartsWithoutNavigating() {
        ChartBrowser browser;
        browser.setWorkspace(searchWorkspace());
        auto *search = browser.findChild<QLineEdit *>();
        const auto *tree = browser.findChild<QTreeView *>();
        QSignalSpy charts(&browser, &ChartBrowser::chartSelected);
        QSignalSpy files(&browser, &ChartBrowser::fileSelected);
        QTest::keyClick(search, Qt::Key_Down); // no search: nothing to move over
        QCOMPARE(highlighted(*tree), QString());
        QTest::keyClicks(search, "f");
        QCOMPARE(highlighted(*tree), QString("a.py/f")); // the first match, skipping folders
        QTest::keyClick(search, Qt::Key_Down);
        QCOMPARE(highlighted(*tree), QString("b.py/f"));
        QTest::keyClick(search, Qt::Key_Down);
        QCOMPARE(highlighted(*tree), QString("b.py/f"));
        QTest::keyClick(search, Qt::Key_Up);
        QTest::keyClick(search, Qt::Key_Up);
        QCOMPARE(highlighted(*tree), QString("a.py/f"));
        QVERIFY(charts.isEmpty());
        QVERIFY(files.isEmpty());
        QCOMPARE(search->text(), QString("f"));
    }
    void enterOpensTheHighlightedMatchAndEndsTheSearch() {
        ChartBrowser browser;
        browser.setWorkspace(searchWorkspace());
        auto *search = browser.findChild<QLineEdit *>();
        QSignalSpy charts(&browser, &ChartBrowser::chartSelected);
        QSignalSpy files(&browser, &ChartBrowser::fileSelected);
        QTest::keyClicks(search, "zzz");
        QTest::keyClick(search, Qt::Key_Return); // no match: nothing happens
        QVERIFY(charts.isEmpty());
        QCOMPARE(search->text(), QString("zzz"));
        search->clear();
        QTest::keyClicks(search, "f");
        QTest::keyClick(search, Qt::Key_Down);
        QTest::keyClick(search, Qt::Key_Return);
        QCOMPARE(charts.size(), 1);
        QCOMPARE(charts[0][0].toInt(), 1);
        QCOMPARE(charts[0][1].toString(), QString("f"));
        QCOMPARE(search->text(), QString());
        // The chart already shown opens again, and skipped functions open as files.
        browser.selectChart({1, "f"});
        QTest::keyClicks(search, "b f");
        QTest::keyClick(search, Qt::Key_Enter);
        QCOMPARE(charts.size(), 2);
        QTest::keyClicks(search, "a h"); // "h" alone matches "Call graph" too
        QTest::keyClick(search, Qt::Key_Return);
        QCOMPARE(files.size(), 1);
        QCOMPARE(files[0][0].toString(), QString("/p/pkg/a.py"));
        QCOMPARE(files[0][1].toString(), QString("h"));
        QCOMPARE(charts.size(), 2);
    }
    void escapeEndsTheSearchAndShowsTheOpenChartAgain() {
        ChartBrowser browser;
        browser.setWorkspace(searchWorkspace());
        auto *search = browser.findChild<QLineEdit *>();
        const auto *tree = browser.findChild<QTreeView *>();
        QSignalSpy charts(&browser, &ChartBrowser::chartSelected);
        browser.selectChart({1, "f"});
        QTest::keyClicks(search, "a g");
        QCOMPARE(highlighted(*tree), QString("a.py/g"));
        QTest::keyClick(search, Qt::Key_Escape);
        QCOMPARE(search->text(), QString());
        QCOMPARE(highlighted(*tree), QString("b.py/f"));
        QCOMPARE(tree->currentIndex().data().toString(), QString("f"));
        QCOMPARE(tree->currentIndex().parent().data().toString(), QString("b.py"));
        QTest::keyClick(search, Qt::Key_Escape);
        QCOMPARE(highlighted(*tree), QString("b.py/f"));
        QVERIFY(charts.isEmpty());
    }
    void chartsMatchOnTheirOwnNameOrFileKeyOnly() {
        // "home" matches the file's absolute path, which shows its charts; they do not match.
        ChartBrowser browser;
        browser.setWorkspace(browserWorkspace({browserEntry(
            "pkg/a", "/home/p/pkg/a.py", 0, {QJsonObject{{"qualname", "f"}, {"line", 1}}})}));
        auto *search = browser.findChild<QLineEdit *>();
        const auto *tree = browser.findChild<QTreeView *>();
        QSignalSpy charts(&browser, &ChartBrowser::chartSelected);
        QTest::keyClicks(search, "home");
        QCOMPARE(highlighted(*tree), QString());
        QTest::keyClick(search, Qt::Key_Down);
        QTest::keyClick(search, Qt::Key_Return);
        QVERIFY(charts.isEmpty());
        search->clear();
        QTest::keyClicks(search, "PKG/A");
        QCOMPARE(highlighted(*tree), QString("a.py/f"));
    }
    void moduleChartsAreSearchable() {
        auto entry = browserEntry("a", "/p/a.py", 0, {QJsonObject{{"qualname", "f"}, {"line", 1}}});
        entry["has_module"] = true;
        ChartBrowser browser;
        browser.setWorkspace(browserWorkspace({entry}));
        auto *search = browser.findChild<QLineEdit *>();
        const auto *tree = browser.findChild<QTreeView *>();
        QSignalSpy charts(&browser, &ChartBrowser::chartSelected);
        QTest::keyClicks(search, "<mod");
        QCOMPARE(highlighted(*tree), QString("a.py/<module>"));
        QTest::keyClick(search, Qt::Key_Return);
        QCOMPARE(charts.size(), 1);
        QCOMPARE(charts[0][0].toInt(), 0);
        QCOMPARE(charts[0][1].toString(), QString("<module>"));
    }
};
QTEST_MAIN(ChartSearchTest)
#include "test_chartsearch.moc"
