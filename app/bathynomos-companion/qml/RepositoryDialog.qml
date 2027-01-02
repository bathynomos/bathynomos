import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import BathynomOS.Companion

// Adds a repository by its address, with a key when it is private.
Dialog {
    id: root

    // The repository is there, and only its key changes.
    property bool known: false
    property bool keyNeeded: false

    function show(repository: string): void {
        Repositories.startOver();
        known = repository !== "";
        keyNeeded = known;
        address.text = repository;
        key.clear();
        open();
        (known ? key : address).forceActiveFocus();
    }

    function add(): void {
        if (send.enabled)
            Repositories.add(address.text, key.text);
    }

    anchors.centerIn: Overlay.overlay
    modal: true
    onClosed: Repositories.startOver()
    title: known ? Words.changeKey : Words.addRepository
    width: Math.min(Tokens.column, Overlay.overlay?.width ?? 0)

    Connections {
        target: Repositories

        function onAdded(): void {
            root.accept();
        }
        function onFailureChanged(): void {
            if (Repositories.failure === Repositories.Closed && Repositories.keyPage(address.text)) {
                root.keyNeeded = true;
                key.forceActiveFocus();
            }
        }
    }
    ColumnLayout {
        width: parent.width
        spacing: Tokens.space2

        Label {
            text: Words.repositoryAddress
        }
        TextField {
            id: address

            Layout.fillWidth: true
            readOnly: root.known
            enabled: !Repositories.adding
            inputMethodHints: Qt.ImhUrlCharactersOnly
            Accessible.name: Words.repositoryAddress
            onTextEdited: {
                Repositories.startOver();
                root.keyNeeded = false;
                key.clear();
            }
            onAccepted: root.add()
        }
        RowLayout {
            Layout.topMargin: Tokens.space2
            visible: root.keyNeeded
            spacing: Tokens.space3

            Glyph {
                glyph: "private"
            }
            Label {
                Layout.fillWidth: true
                text: Words.privateRepository
                wrapMode: Text.Wrap
            }
        }
        Label {
            Layout.topMargin: Tokens.space2
            visible: root.keyNeeded
            text: Words.repositoryKey
        }
        RowLayout {
            visible: root.keyNeeded
            spacing: Tokens.space2

            TextField {
                id: key

                Layout.fillWidth: true
                enabled: !Repositories.adding
                echoMode: TextInput.Password
                inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText
                Accessible.name: Words.repositoryKey
                onTextEdited: Repositories.startOver()
                onAccepted: root.add()
            }
            ActionButton {
                text: Words.createKey
                glyph: "site"
                onClicked: Qt.openUrlExternally(Repositories.keyPage(address.text))
            }
        }
        Label {
            Layout.fillWidth: true
            visible: root.keyNeeded
            text: Words.repositoryKeyText
            opacity: Tokens.quiet
            wrapMode: Text.Wrap
        }
        RowLayout {
            Layout.topMargin: Tokens.space2
            // Without a key, the question of the key says it.
            visible: failure.text && !(Repositories.failure === Repositories.Closed && root.keyNeeded && !key.text)
            spacing: Tokens.space3

            Glyph {
                glyph: "warning"
            }
            Label {
                id: failure

                Layout.fillWidth: true
                text: Words.failure(Repositories.failure)
                wrapMode: Text.Wrap
            }
        }
    }
    footer: DialogButtonBox {
        ActionButton {
            text: Words.cancel
            DialogButtonBox.buttonRole: DialogButtonBox.RejectRole
        }
        ActionButton {
            id: send

            text: Repositories.adding ? Words.checking : root.known ? Words.save : Words.add
            glyph: root.known ? "key" : "addRepository"
            highlighted: true
            enabled: !Repositories.adding && address.text.trim() && (!root.keyNeeded || key.text.trim())
            // The dialog stays until the repository answers.
            DialogButtonBox.buttonRole: DialogButtonBox.ActionRole
            onClicked: root.add()
        }
    }
}
