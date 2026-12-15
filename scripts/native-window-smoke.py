"""Open two accessible windows in one process for the Cua Driver smoke test."""

import argparse
from pathlib import Path

from PyQt5.QtWidgets import QApplication, QPushButton, QVBoxLayout, QWidget


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("effect", type=Path, help="A new file to record an Apply click")
    args = parser.parse_args()
    if args.effect.exists():
        parser.error("Choose an effect file that does not exist")

    app = QApplication(["lynn-native-window-smoke"])
    app.setApplicationName("Lynn native window smoke")

    approved = QWidget()
    approved.setWindowTitle("Lynn test fixture")
    layout = QVBoxLayout(approved)
    button = QPushButton("Apply")
    button.setAccessibleName("Apply")

    def apply():
        args.effect.write_text("applied", encoding="utf-8")
        button.setAccessibleName("Applied")
        button.setText("Applied")

    button.clicked.connect(apply)
    layout.addWidget(button)
    approved.resize(400, 250)
    approved.show()

    sibling = QWidget()
    sibling.setWindowTitle("Lynn sibling fixture")
    sibling.resize(260, 160)
    sibling.move(420, 0)
    sibling.show()
    return app.exec()


if __name__ == "__main__":
    raise SystemExit(main())
