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
    void aViewOutsideTheHistoryBecomesTheEntryAfterItsOwn() {
        History history;
        history.refs = {ChartRef(0, "a"), ChartRef(0, "c")};
        history.index = 0;
        history.outside = true; // b was removed, and returns
        history.enter(ChartRef(0, "b"));
        QCOMPARE(history.refs,
                 QVector<ChartRef>({ChartRef(0, "a"), ChartRef(0, "b"), ChartRef(0, "c")}));
        QCOMPARE(history.index, 1);
        QVERIFY(!history.outside);
        QVERIFY(history.canGo(1)); // c is still ahead
        history.index = 0;
        history.outside = true;
        history.enter(ChartRef(0, "b")); // already the next entry
        QCOMPARE(history.refs.size(), 3);
        QCOMPARE(history.index, 1);
        history.refs.clear();
        history.index = -1;
        history.outside = true;
        history.enter(ChartRef(0, "a"));
        QCOMPARE(history.refs, QVector<ChartRef>({ChartRef(0, "a")}));
        QCOMPARE(history.index, 0);
    }
};
QTEST_MAIN(HistoryTest)
#include "test_history.moc"
