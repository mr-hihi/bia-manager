# 1. Giao ca & chấm công (Shift handover & attendance)

> Feature map of 1 domain — persona: cashiers, managers, any staff whose role holds "Chấm công" · main entity: shift + attendance row · capacity prefix: `BANHANG.CHOTCA`, `NHANVIEN.CHAMCONG`, `NHANVIEN.GIOCONG.*` · related: [Payroll](2-payroll.md). Detail: [test cases](../test-cases/1-shift-attendance.md).

```mermaid
mindmap
  root((Shift handover and attendance))
    Attendance clock
      Automatic clock-in
      Clock page
      Waiters at the counter
      Leave work
      Forgotten clock-out
    Shift cash
      Shift cash count
      Shift handover
      End of working day
      Shift history
    Attendance records
      Own attendance
      All staff attendance
      Attendance correction
      Attendance Excel export
```
