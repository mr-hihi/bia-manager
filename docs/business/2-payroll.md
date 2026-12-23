# 2. Tính lương (Payroll)

> Feature map of 1 domain — persona: director, managers whose role holds "Xem / sửa lương" · main entity: hourly rate + monthly payroll · capacity prefix: `NHANVIEN.LUONG` · related: [Shift handover & attendance](1-shift-attendance.md). Detail: [test cases](../test-cases/2-payroll.md).

```mermaid
mindmap
  root((Payroll))
    Pay setup
      Hourly rate
    Monthly payroll
      Monthly pay
      Bonus or deduction
      Payroll Excel export
    Month closing
      Close the month
      Reopen the month
```
