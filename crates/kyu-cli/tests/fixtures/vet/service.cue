package service

#Config: {
	name: string & !=""
	port: *8080 | int & >=1 & <=65535
}
