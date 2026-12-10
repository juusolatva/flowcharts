#include "history.h"

#include <QtTest>

using namespace flowcharts;

class HistoryTest : public QObject {
    Q_OBJECT
private slots:
    void backAndForwardMoveThroughTheCharts() {
        History history;
        QVERIFY(!history.canGo(-1));
        QVERIFY(!history.canGo(1));
        history.refs = {ChartRef{}, ChartRef(0, "f"), ChartRef(0, "g")};
        history.index = 1;
        QCOMPARE(history.target(-1), 0);
        QCOMPARE(history.target(1), 2);
        QVERIFY(history.canGo(-1));
        QVERIFY(history.canGo(1));
        history.index = 0;
        QVERIFY(!history.canGo(-1));
        history.index = 2;
        QVERIFY(!history.canGo(1));
    }
    void aViewOutsideTheHistoryStandsAfterItsEntry() {
        History history;
        history.refs = {ChartRef{}, ChartRef(0, "f"), ChartRef(0, "g")};
        history.index = 1;
        history.outside = true; // a file or notice shown after f
        QCOMPARE(history.target(-1), 1);
        QCOMPARE(history.target(1), 2);
        history.index = 0;
        QVERIFY(history.canGo(-1)); // back to the call graph
        history.index = -1;         // shown before every entry
        QVERIFY(!history.canGo(-1));
        QCOMPARE(history.target(1), 0);
        QVERIFY(history.canGo(1));
    }
    void actionsFollowWhereTheHistoryCanGo() {
        QAction back;
        QAction forward;
        History history;
        history.back = &back;
        history.forward = &forward;
        history.refs = {ChartRef(0, "f")};
        history.index = 0;
        history.updateActions();
        QVERIFY(!back.isEnabled());
        QVERIFY(!forward.isEnabled());
        history.outside = true;
        history.updateActions();
        QVERIFY(back.isEnabled());
        QVERIFY(!forward.isEnabled());
    }
};
QTEST_MAIN(HistoryTest)
#include "test_history.moc"
