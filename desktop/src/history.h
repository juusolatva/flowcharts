#pragma once

#include "chartref.h"

#include <QAction>
#include <QVector>

namespace flowcharts {

// The charts visited, for Back and Forward.
struct History {
    QVector<ChartRef> refs;
    int index = -1;
    // The view shown is no entry (a file, or a notice where a chart was): it stands just after
    // refs[index], so Back returns to that entry.
    bool outside = false;
    QAction *back = nullptr;
    QAction *forward = nullptr;
    // The entry Back (delta -1) or Forward (+1) shows; out of range when there is none.
    int target(int delta) const { return index + delta + (outside && delta < 0 ? 1 : 0); }
    bool canGo(int delta) const { return target(delta) >= 0 && target(delta) < refs.size(); }
    // Makes the view outside the history (a chart that returned, or a skipped function fixed)
    // the entry after refs[index], keeping the entries ahead.
    void enter(const ChartRef &ref) {
        if (index + 1 >= refs.size() || !(refs[index + 1] == ref))
            refs.insert(index + 1, ref);
        ++index;
        outside = false;
    }
    void updateActions() const {
        back->setEnabled(canGo(-1));
        forward->setEnabled(canGo(1));
    }
};

} // namespace flowcharts
