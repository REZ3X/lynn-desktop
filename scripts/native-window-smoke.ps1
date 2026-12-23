param([Parameter(Mandatory = $true)][string] $Effect)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[System.Windows.Forms.Application]::EnableVisualStyles()

$form = [System.Windows.Forms.Form]::new()
$form.Text = 'Lynn test fixture'
$form.Size = [System.Drawing.Size]::new(400, 250)
$form.StartPosition = 'Manual'
$form.Location = [System.Drawing.Point]::new(80, 90)

$apply = [System.Windows.Forms.Button]::new()
$apply.Text = 'Apply'
$apply.AccessibleName = 'Apply'
$apply.Location = [System.Drawing.Point]::new(15, 12)
$apply.Add_Click({
    [System.IO.File]::WriteAllText($Effect, 'applied')
    $apply.Text = 'Applied'
    $apply.AccessibleName = 'Applied'
})
$form.Controls.Add($apply)

$title = [System.Windows.Forms.TextBox]::new()
$title.AccessibleName = 'Report title'
$title.Location = [System.Drawing.Point]::new(15, 50)
$title.Width = 260
$title.Add_TextChanged({
    [System.IO.File]::WriteAllText([System.IO.Path]::ChangeExtension($Effect, 'text'), $title.Text)
})
$title.Add_KeyDown({
    param($sender, $eventArgs)
    if ($eventArgs.KeyCode -eq [System.Windows.Forms.Keys]::Enter) {
        [System.IO.File]::WriteAllText([System.IO.Path]::ChangeExtension($Effect, 'key'), 'enter')
        $eventArgs.SuppressKeyPress = $true
    }
})
$form.Controls.Add($title)

$scroll = [System.Windows.Forms.ListBox]::new()
$scroll.AccessibleName = 'Scrollable list'
$scroll.Location = [System.Drawing.Point]::new(15, 85)
$scroll.Size = [System.Drawing.Size]::new(260, 105)
for ($index = 1; $index -le 30; $index++) {
    [void]$scroll.Items.Add("Item $index")
}
$form.Controls.Add($scroll)

# Observe the actual viewport position independently of input delivery.
$observer = [System.Windows.Forms.Timer]::new()
$observer.Interval = 50
$observer.Add_Tick({
    if ($scroll.TopIndex -gt 0) {
        [System.IO.File]::WriteAllText([System.IO.Path]::ChangeExtension($Effect, 'scroll'), [string]$scroll.TopIndex)
        $observer.Stop()
    }
})
$observer.Start()

$sibling = [System.Windows.Forms.Form]::new()
$sibling.Text = 'Lynn sibling fixture'
$sibling.Size = [System.Drawing.Size]::new(260, 160)
$sibling.StartPosition = 'Manual'
$sibling.Location = [System.Drawing.Point]::new(510, 90)
$form.Add_Shown({
    $sibling.Show()
    $form.Update()
    $sibling.Update()
    if ($form.Visible -and $sibling.Visible -and $form.IsHandleCreated -and $sibling.IsHandleCreated) {
        [System.IO.File]::WriteAllText([System.IO.Path]::ChangeExtension($Effect, 'ready'), 'ready')
    }
})
[System.Windows.Forms.Application]::Run($form)
