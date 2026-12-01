function DiagnosticDetails(const FileName: String): String;
var
  Lines: TArrayOfString;
  Summary: String;
  I: Integer;
begin
  Result := #13#10#13#10 + 'Registro completo: ' + FileName;
  { LoadStringsFromFile decodifica os registros UTF-8 escritos pelo Silli. }
  if LoadStringsFromFile(FileName, Lines) then
  begin
    Summary := '';
    for I := 0 to GetArrayLength(Lines) - 1 do
    begin
      if Summary <> '' then Summary := Summary + ' ';
      Summary := Summary + Lines[I];
      if Length(Summary) > 400 then Break;
    end;
    if Length(Summary) > 400 then Summary := Copy(Summary, 1, 400) + '...';
    if Summary <> '' then Result := #13#10#13#10 + 'Detalhes: ' + Summary + Result;
  end;
end;
