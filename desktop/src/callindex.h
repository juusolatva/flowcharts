#pragma once

#include "chartref.h"

#include <QHash>
#include <QJsonObject>
#include <QPair>
#include <QVector>

namespace flowcharts {

// Who calls whom, from a workspace snapshot's "edges". Edges that are malformed or name a
// chart no file in the snapshot has are left out.
class CallIndex {
public:
    CallIndex() = default;
    explicit CallIndex(const QJsonObject &snapshot);
    QVector<FunctionLink> callers(const ChartRef &ref) const;
    QVector<FunctionLink> callees(const ChartRef &ref) const;

private:
    using Key = QPair<int, QString>;
    QHash<Key, QVector<FunctionLink>> m_callers;
    QHash<Key, QVector<FunctionLink>> m_callees;
};

} // namespace flowcharts
