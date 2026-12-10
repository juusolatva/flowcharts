#pragma once

#include <QString>

namespace flowcharts {

struct ChartRef {
    int document = -1; // -1 denotes the run's call graph
    QString qualname;
    ChartRef() = default;
    ChartRef(int doc, const QString &name) : document(doc), qualname(name) {}
    friend bool operator==(const ChartRef &a, const ChartRef &b) {
        return a.document == b.document && a.qualname == b.qualname;
    }
};

// A function chart another one calls or is called by, named for a list of links.
struct FunctionLink {
    ChartRef chart;
    QString label; // The qualname, followed by the file key when several files define it.
    friend bool operator==(const FunctionLink &a, const FunctionLink &b) {
        return a.chart == b.chart && a.label == b.label;
    }
};

} // namespace flowcharts
