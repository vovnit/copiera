import SwiftUI

/// Horizontally scrolling filter chips. Exclusive selection; "All" resets.
public struct FilterBar: View {
    @Binding var selection: HistoryFilter

    public init(selection: Binding<HistoryFilter>) {
        _selection = selection
    }

    public var body: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 6) {
                ForEach(HistoryFilter.allCases) { filter in
                    let selected = filter == selection
                    Button {
                        selection = filter
                    } label: {
                        Label { Text(filter.title) } icon: { Image(systemName: filter.systemImage) }
                            .labelStyle(.titleOnly)
                            .padding(.horizontal, 12)
                            .padding(.vertical, 6)
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(selected ? Color.accentColor : .primary)
                    .background(selected ? Color.accentColor.opacity(0.15) : .clear, in: .capsule)
                    .accessibilityAddTraits(selected ? .isSelected : [])
                }
            }
        }
        .scrollIndicators(.never)
    }
}
